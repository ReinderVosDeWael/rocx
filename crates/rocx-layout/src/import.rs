use crate::{FlowAlign, FlowStyle, PageSpec, ParagraphSize, SectionPages, SizeSpan};
use rocx::editor::{
    BodyBlock, ImportedDocument, ImportedInline, ImportedInlineNode, ImportedParagraph,
    ImportedSection, LayoutField, LayoutValue,
    layout_bridge::{
        ResolvedParagraphSizes, resolve_font_sizes, resolve_sectioned_font_sizes,
        verify_direct_flow, verify_plain_flow,
    },
};
use rocx::{BreakType, RunFormat};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Plain,
    Direct,
    Sized(i32),
    Sectioned(i32),
}

type SectionFlow = (Vec<String>, PageSpec, Vec<FlowStyle>);

pub(crate) struct Projection {
    pub text: Vec<String>,
    pub page: PageSpec,
    pub styles: Vec<FlowStyle>,
    pub sizes: Vec<ParagraphSize>,
    pub(crate) draft_sizes: Vec<i32>,
    pub(crate) sections: Vec<SectionPages>,
    pub(crate) story_margins: Vec<crate::stories::StoryMargins>,
}

/// Project a plain, single-section, single-column DOCX body into prototype
/// layout input. The returned paragraph indices are also indices into
/// [`ImportedDocument::body`]; no blocks are skipped.
///
/// Requires explicit page width, height, and all four body margins. Twips
/// round to the nearest 1/64 point. The layout session supplies the only font
/// and size and uses its own line metrics. This profile does not carry
/// direct paragraph spacing or indents.
/// Only ordinary unformatted runs, empty paragraphs, and inline line breaks
/// are supported. A line break occupies one scalar (`\n`) in the projection.
/// Boundary spaces in a text element require `xml:space="preserve"`.
/// Drawing a caret does not guarantee eligibility for a `rocx` text edit.
///
/// This is not a Word layout or conformance check. The main body's direct
/// markup is checked even where the typed views omit it; for example,
/// individual column definitions, alternate-unit indents and spacing, and
/// nontrivial line-break clearing are refused. An absent column count means
/// one column. Styles (including Normal), package settings (such as mirrored
/// margins and compatibility mode), and other package-level formatting are
/// not resolved. Callers must supply known left-to-right input whose effective
/// flow does not depend on those features. The layout session separately
/// checks character and font coverage.
pub fn plain_section(doc: &ImportedDocument) -> Result<(Vec<String>, PageSpec), String> {
    let projection = project_section(doc, Profile::Plain)?;
    Ok((projection.text, projection.page))
}

/// The bound DOCX profile adds direct `left`, `center`, and `right` alignment
/// and direct `before`/`after` spacing in nonnegative twips. It also accepts
/// nonnegative `left`/`right` indents and either `firstLine` or `hanging`.
/// Only the first row uses the `firstLine` or `hanging` adjustment or an
/// explicit `pageBreakBefore`, even if the paragraph spans pages.
/// Hanging subtracts from the left indent and cannot cross the page content's
/// left edge. Missing values mean left alignment and zero spacing/indents;
/// no inheritance or defaults are read.
/// Each wrapped row is aligned separately, and between paragraphs on the same
/// page the larger spacing wins. Other paragraph properties retain the
/// [`plain_section`] restrictions.
pub(crate) fn section_flow(doc: &ImportedDocument) -> Result<SectionFlow, String> {
    let projection = project_section(doc, Profile::Direct)?;
    Ok((projection.text, projection.page, projection.styles))
}

pub(crate) fn section_sized_flow(
    doc: &ImportedDocument,
    baseline: i32,
) -> Result<Projection, String> {
    project_section(doc, Profile::Sized(baseline))
}

pub(crate) fn sectioned_flow(doc: &ImportedDocument, baseline: i32) -> Result<Projection, String> {
    project_section(doc, Profile::Sectioned(baseline))
}

fn project_section(doc: &ImportedDocument, profile: Profile) -> Result<Projection, String> {
    let sections = doc.sections().map_err(|e| format!("section layout: {e}"))?;
    let mut page_sections = Vec::new();
    let mut story_margins = Vec::new();
    let page = if matches!(profile, Profile::Sectioned(_)) {
        let mut start = 0;
        for (index, section) in sections.iter().enumerate() {
            if section.body_start != start || section.body_end > doc.body().len() {
                return Err(format!("section {index}: inconsistent body range"));
            }
            if section.body_end <= start {
                return Err(format!(
                    "section {index}: empty section range is unsupported"
                ));
            }
            page_sections.push(SectionPages {
                end: section.body_end,
                spec: page_spec(section, index)?,
            });
            let distance = |field| match section.layout.get(&field) {
                Some(LayoutValue::Integer(twips)) => layout_measure(*twips, &field.name())
                    .map(Some)
                    .map_err(|error| format!("section {index}: {error}")),
                _ => Ok(None),
            };
            story_margins.push(crate::stories::StoryMargins {
                header: distance(LayoutField::MarginHeader)?,
                footer: distance(LayoutField::MarginFooter)?,
            });
            start = section.body_end;
        }
        if start != doc.body().len() {
            return Err("section ranges do not cover the body".into());
        }
        page_sections
            .first()
            .ok_or("expected at least one section")?
            .spec
    } else {
        let [section] = sections.as_slice() else {
            return Err("expected exactly one section".into());
        };
        page_spec(section, 0)?
    };
    if !matches!(profile, Profile::Sectioned(_))
        && !doc
            .stories()
            .map_err(|e| format!("section 0: {e}"))?
            .is_empty()
    {
        return Err("section 0: headers and footers are unsupported".into());
    }
    let body = doc.body();
    let resolved = if let Profile::Sized(baseline) | Profile::Sectioned(baseline) = profile {
        let resolved = match profile {
            Profile::Sectioned(_) => resolve_sectioned_font_sizes(doc, baseline),
            _ => resolve_font_sizes(doc, baseline),
        }
        .map_err(|e| e.to_string())?;
        if resolved.len() != body.len() {
            return Err("sized source and body projection differ".into());
        }
        resolved
    } else {
        Vec::new()
    };
    let mut sizes = Vec::with_capacity(resolved.len());
    let draft_sizes = resolved
        .iter()
        .map(|size| match size.run_sizes.as_slice() {
            [size] => *size,
            _ => size.default_size,
        })
        .collect();
    let mut paragraphs = Vec::with_capacity(body.len());
    let mut styles = match profile {
        Profile::Plain => Vec::new(),
        _ => Vec::with_capacity(body.len()),
    };
    for (index, block) in body.iter().enumerate() {
        let paragraph = match block {
            BodyBlock::Paragraph(p) => p,
            BodyBlock::Table(_) => return Err(format!("body block {index}: unsupported table")),
            BodyBlock::ContentControl(_) => {
                return Err(format!("body block {index}: unsupported content control"));
            }
            BodyBlock::Opaque(name) => {
                return Err(format!("body block {index}: unsupported element {name}"));
            }
            _ => return Err(format!("body block {index}: unsupported block")),
        };
        let contextualize = |e| format!("body block {index}: {e}");
        let style = paragraph_style(paragraph, profile).map_err(contextualize)?;
        let (text, size) = if matches!(profile, Profile::Sectioned(_)) {
            // The sectioned opener validates and projects numbering after
            // the guarded text/size projection, before composing geometry.
            project_runs(&paragraph.inline_structure, resolved.get(index))
        } else {
            paragraph_text(doc, paragraph, resolved.get(index))
        }
        .map_err(contextualize)?;
        paragraphs.push(text);
        if let Some(size) = size {
            sizes.push(size);
        }
        if profile != Profile::Plain {
            styles.push(style);
        }
    }
    match profile {
        Profile::Plain => verify_plain_flow(doc),
        Profile::Direct => verify_direct_flow(doc),
        Profile::Sized(_) | Profile::Sectioned(_) => Ok(()),
    }
    .map_err(|e| e.to_string())?;
    Ok(Projection {
        text: paragraphs,
        page,
        styles,
        sizes,
        draft_sizes,
        sections: page_sections,
        story_margins,
    })
}

pub(crate) fn layout_measure(twips: i32, name: &str) -> Result<i32, String> {
    if twips < 0 {
        return Err(format!("negative {name}"));
    }
    signed_layout_measure(twips, name)
}

fn signed_layout_measure(twips: i32, name: &str) -> Result<i32, String> {
    // 64/20 = 16/5; round to nearest symmetrically for hanging indents.
    let scaled = i64::from(twips) * 16;
    i32::try_from((scaled + scaled.signum() * 2) / 5)
        .map_err(|_| format!("{name} exceeds layout range"))
}

fn page_spec(section: &ImportedSection, index: usize) -> Result<PageSpec, String> {
    use LayoutField::*;
    use LayoutValue::{Boolean, Integer, Token};
    if section.section_type_xml.is_some()
        && section.section_type != Some(rocx::SectionType::NextPage)
    {
        return Err(format!("section {index}: unsupported section type"));
    }
    for (&field, value) in &section.layout {
        let supported = match (field, value) {
            (PageWidth | PageHeight | MarginTop | MarginBottom | MarginLeft | MarginRight, _) => {
                true
            }
            // No active grid mode is the default; some producers still record a pitch.
            (
                Orientation | Margins | MarginHeader | MarginFooter | ColumnSpace | GridPitch
                | SectionType,
                _,
            ) => true,
            (ColumnCount, Integer(1)) | (MarginGutter | GridCharSpace, Integer(0)) => true,
            (ColumnSeparator | TitlePage | Bidi | RtlGutter, Boolean(false)) => true,
            (VerticalAlign, Token(token)) => token == "top",
            (GridMode, Token(token)) => token == "default",
            _ => false,
        };
        if !supported {
            return Err(format!("section {index}: unsupported {}", field.name()));
        }
    }

    let measure = |field: LayoutField| {
        let Some(Integer(twips)) = section.layout.get(&field) else {
            return Err(format!(
                "section {index}: expected explicit {}",
                field.name()
            ));
        };
        layout_measure(*twips, &field.name()).map_err(|e| format!("section {index}: {e}"))
    };
    let page = PageSpec {
        width: measure(PageWidth)?,
        height: measure(PageHeight)?,
        left: measure(MarginLeft)?,
        right: measure(MarginRight)?,
        top: measure(MarginTop)?,
        bottom: measure(MarginBottom)?,
        space_before: 0,
        space_after: 0,
    };
    if i64::from(page.left) + i64::from(page.right) >= i64::from(page.width)
        || i64::from(page.top) + i64::from(page.bottom) >= i64::from(page.height)
    {
        return Err(format!("section {index}: margins leave no body area"));
    }
    Ok(page)
}

fn paragraph_style(paragraph: &ImportedParagraph, profile: Profile) -> Result<FlowStyle, String> {
    use LayoutField::*;
    use LayoutValue::{Boolean, Integer, Token};
    if paragraph.mark_revision.is_some() {
        return Err("unsupported paragraph mark revision".into());
    }
    let align = match (profile, paragraph.alignment_xml.as_deref()) {
        (_, None | Some("left")) => FlowAlign::Left,
        (_, Some("center")) if profile != Profile::Plain => FlowAlign::Center,
        (_, Some("right")) if profile != Profile::Plain => FlowAlign::Right,
        (Profile::Plain, _) => return Err("unsupported paragraph alignment (expected left)".into()),
        (_, _) => {
            return Err("unsupported paragraph alignment (expected left, center, or right)".into());
        }
    };
    let mut style = FlowStyle {
        align,
        ..FlowStyle::default()
    };
    for (&field, value) in &paragraph.layout {
        match (field, value) {
            (Alignment, Token(token)) if paragraph.alignment_xml.as_deref() == Some(token) => (),
            (StyleId, Token(_)) if matches!(profile, Profile::Sized(_) | Profile::Sectioned(_)) => {
            }
            (PageBreakBefore, Boolean(value)) if profile != Profile::Plain => {
                style.page_break_before = *value;
            }
            (KeepTogether, Boolean(value)) if profile != Profile::Plain => {
                style.keep_lines = *value;
            }
            (KeepWithNext, Boolean(value)) if profile != Profile::Plain => {
                style.keep_next = *value;
            }
            (WidowControl, Boolean(value)) if profile != Profile::Plain => {
                style.widow_control = *value;
            }
            (SpaceBefore, Integer(twips)) if profile != Profile::Plain => {
                style.before = layout_measure(*twips, "paragraph spaceBefore")?;
            }
            (SpaceAfter, Integer(twips)) if profile != Profile::Plain => {
                style.after = layout_measure(*twips, "paragraph spaceAfter")?;
            }
            (LeftIndent, Integer(twips)) if profile != Profile::Plain => {
                style.left = layout_measure(*twips, "paragraph leftIndent")?;
            }
            (RightIndent, Integer(twips)) if profile != Profile::Plain => {
                style.right = layout_measure(*twips, "paragraph rightIndent")?;
            }
            (FirstLineIndent, Integer(twips)) if profile != Profile::Plain => {
                style.first_line = signed_layout_measure(*twips, "paragraph firstLineIndent")?;
            }
            (
                KeepWithNext | KeepTogether | PageBreakBefore | WidowControl | SuppressLineNumbers
                | ParagraphBidi | SnapToGrid | ContextualSpacing | MirrorIndents,
                Boolean(false),
            ) => (),
            _ => return Err(format!("unsupported paragraph {}", field.name())),
        }
    }
    Ok(style)
}

fn paragraph_text(
    doc: &ImportedDocument,
    paragraph: &ImportedParagraph,
    metrics: Option<&ResolvedParagraphSizes>,
) -> Result<(String, Option<ParagraphSize>), String> {
    let projected = project_runs(&paragraph.inline_structure, metrics)?;
    if doc
        .paragraph_numbering(&paragraph.anchor)
        .map_err(|e| e.to_string())?
        .is_some()
    {
        return Err("unsupported paragraph numbering".into());
    }
    Ok(projected)
}

pub(crate) fn project_runs(
    inlines: &[ImportedInlineNode],
    metrics: Option<&ResolvedParagraphSizes>,
) -> Result<(String, Option<ParagraphSize>), String> {
    let mut text = String::new();
    let mut spans: Vec<SizeSpan> = Vec::new();
    let mut end = 0u32;
    if metrics.is_some_and(|m| m.run_sizes.len() != inlines.len()) {
        return Err("resolved run sizes differ from the paragraph projection".into());
    }
    for (index, node) in inlines.iter().enumerate() {
        let ImportedInlineNode::Run(run) = node else {
            let kind = match node {
                ImportedInlineNode::Hyperlink(_) => "hyperlink",
                ImportedInlineNode::Revision(_) => "revision",
                ImportedInlineNode::Fraction { .. } => "fraction",
                ImportedInlineNode::Opaque(name) => name,
                _ => "inline node",
            };
            return Err(format!("inline {index}: unsupported {kind}"));
        };
        let expected_format = RunFormat {
            size: metrics.and(run.format.size),
            ..RunFormat::default()
        };
        if run.has_opaque_formatting
            || run.property_revision.is_some()
            || run.hidden.is_some()
            || run.format != expected_format
        {
            return Err(format!("run {index}: unsupported run formatting"));
        }
        let first_byte = text.len();
        for item in &run.items {
            match item {
                ImportedInline::Text(s) if !s.chars().any(char::is_control) => text.push_str(s),
                ImportedInline::Break(BreakType::Line | BreakType::TextWrapping) => text.push('\n'),
                _ => return Err(format!("run {index}: unsupported run content")),
            }
        }
        if let Some(metrics) = metrics
            && text.len() != first_byte
        {
            end = u32::try_from(text[first_byte..].chars().count())
                .ok()
                .and_then(|count| end.checked_add(count))
                .ok_or("too many scalars")?;
            let size = metrics.run_sizes[index];
            if let Some(previous) = spans.last_mut().filter(|span| span.size == size) {
                previous.end = end;
            } else {
                spans.push(SizeSpan { end, size });
            }
        }
    }
    let size = metrics.map(|metrics| {
        if spans.len() == 1 && spans[0].size == metrics.default_size {
            spans.clear();
        }
        ParagraphSize {
            default: metrics.default_size,
            spans,
        }
    });
    Ok((text, size))
}
