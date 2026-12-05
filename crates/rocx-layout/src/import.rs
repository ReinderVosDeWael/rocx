use crate::{
    BookmarkRange, FlowAlign, FlowStyle, PageSpec, ParagraphSize, SectionPages, SectionStart,
    SizeSpan,
    bookmarks::{BOOKMARK_MISMATCH, BookmarkLinkSpan, BookmarkProjection},
    comments::{COMMENT_MISMATCH, CommentMarker, CommentProjection, CommentRange},
    glyph_colors::ColorSpan,
    hyperlinks::LinkSpan,
    inline_images::{DrawingPaint, ImageInput},
    line_numbers::{LineNumbering, Restart, SectionLineNumbering},
    table_layout::{CellInput, TableInput},
    text::{TabAlignment, TabStop},
    underlines::UnderlineSpan,
};
use rocx::editor::{
    BodyBlock, ImportedDocument, ImportedInline, ImportedInlineNode, ImportedParagraph,
    ImportedRowChild, ImportedSection, ImportedTable, ImportedTableChild, LayoutField, LayoutValue,
    layout_bridge::{
        FixedGridTable, ResolvedBodyHyperlink, ResolvedFixedGridTable, ResolvedHyperlinkTarget,
        ResolvedLineSpacing, ResolvedParagraphSizes, ResolvedParagraphSpacing,
        ResolvedStoredInline, ResolvedWeightedCell, StoredColor, StoredInlineKind, StoredRunKind,
        resolve_direct_font_faces, resolve_font_sizes, resolve_sectioned_direct_font_flow,
        resolve_sectioned_table_flow, verify_direct_flow, verify_plain_flow,
    },
};
use rocx::{BreakType, Color, RunFormat, TableAlignment, Underline};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile<'a> {
    Plain,
    Direct,
    Sized(i32),
    DirectFaces {
        baseline: i32,
        primary: &'a str,
        alternate: &'a str,
        theme_verified: [bool; 2],
        sectioned: bool,
    },
    Sectioned(i32, &'a [u8]),
}

impl Profile<'_> {
    fn uses_resolved_sizes(self) -> bool {
        matches!(
            self,
            Self::Sized(_) | Self::DirectFaces { .. } | Self::Sectioned(..)
        )
    }
}

type SectionFlow = (Vec<String>, PageSpec, Vec<FlowStyle>);

pub(crate) struct Projection {
    pub text: Vec<String>,
    pub page: PageSpec,
    pub styles: Vec<FlowStyle>,
    pub sizes: Vec<ParagraphSize>,
    pub face_slots: Vec<u8>,
    // Sectioned body slots, including an empty entry for each table or image.
    pub(crate) colors: Vec<Vec<ColorSpan>>,
    pub(crate) underlines: Vec<Vec<UnderlineSpan>>,
    pub(crate) tab_stops: Vec<Vec<TabStop>>,
    pub(crate) field_paragraphs: Vec<(usize, StoredInlineKind)>,
    pub(crate) control_paragraphs: Vec<usize>,
    pub(crate) revision_paragraphs: Vec<usize>,
    pub(crate) page_break_paragraphs: Vec<usize>,
    // One entry per source body slot; legacy profiles and non-text slots contain no links.
    pub(crate) links: Vec<Vec<LinkSpan>>,
    pub(crate) bookmarks: Vec<BookmarkRange>,
    pub(crate) bookmark_links: Vec<BookmarkLinkSpan>,
    pub(crate) comment_ranges: Vec<CommentRange>,
    pub(crate) draft_sizes: Vec<i32>,
    pub(crate) sections: Vec<SectionPages>,
    pub(crate) section_numbering: Vec<crate::page_numbers::SectionNumbering>,
    pub(crate) line_numbering: Option<LineNumbering>,
    pub(crate) page_borders: Vec<Option<rocx::PageBorders>>,
    pub(crate) story_margins: Vec<crate::stories::StoryMargins>,
    pub(crate) even_page_stories: bool,
    pub(crate) tables: Vec<TableInput>,
    pub(crate) images: Vec<ImageInput>,
    pub(crate) footnotes: Vec<rocx::editor::layout_bridge::ResolvedFootnote>,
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

pub(crate) fn weight_pair_page(doc: &ImportedDocument, profile: &str) -> Result<PageSpec, String> {
    let sections = doc.sections().map_err(|e| e.to_string())?;
    let [section] = sections.as_slice() else {
        return Err("expected exactly one section".into());
    };
    section_start(section, 0, false)?;
    if !doc
        .stories()
        .map_err(|e| format!("section 0: {e}"))?
        .is_empty()
    {
        return Err(format!(
            "section 0: unsupported margin stories in {profile} profile"
        ));
    }
    page_spec(section, 0, false)
}

pub(crate) fn weighted_table_sections(
    doc: &ImportedDocument,
) -> Result<(Vec<SectionPages>, Vec<crate::stories::StoryMargins>), String> {
    let sections = doc.sections().map_err(|error| error.to_string())?;
    let mut end = 0;
    let mut margins = Vec::new();
    let pages = sections
        .iter()
        .enumerate()
        .map(|(index, section)| {
            if section.body_start != end
                || section.body_end <= end
                || section.body_end > doc.body().len()
            {
                return Err(format!("section {index}: inconsistent weighted body range"));
            }
            section_start(section, index, false)?;
            end = section.body_end;
            margins.push(section_story_margins(section, index)?);
            Ok(SectionPages::next(end, page_spec(section, index, true)?))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if pages.is_empty() || end != doc.body().len() {
        return Err("weighted section ranges do not cover the body".into());
    }
    Ok((pages, margins))
}

fn section_story_margins(
    section: &ImportedSection,
    index: usize,
) -> Result<crate::stories::StoryMargins, String> {
    let distance = |field| match section.layout.get(&field) {
        Some(LayoutValue::Integer(twips)) => layout_measure(*twips, &field.name())
            .map(Some)
            .map_err(|error| format!("section {index}: {error}")),
        _ => Ok(None),
    };
    Ok(crate::stories::StoryMargins {
        header: distance(LayoutField::MarginHeader)?,
        footer: distance(LayoutField::MarginFooter)?,
        title_page: matches!(
            section.layout.get(&LayoutField::TitlePage),
            Some(LayoutValue::Boolean(true))
        ),
    })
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

pub(crate) fn section_direct_font_flow(
    doc: &ImportedDocument,
    baseline: i32,
    primary_name: &str,
    alternate_name: &str,
    theme_verified: [bool; 2],
    sectioned: bool,
) -> Result<Projection, String> {
    project_section(
        doc,
        Profile::DirectFaces {
            baseline,
            primary: primary_name,
            alternate: alternate_name,
            theme_verified,
            sectioned,
        },
    )
}

pub(crate) fn sectioned_flow(
    doc: &ImportedDocument,
    baseline: i32,
    font: &[u8],
) -> Result<Projection, String> {
    project_section(doc, Profile::Sectioned(baseline, font))
}

fn project_section(doc: &ImportedDocument, profile: Profile<'_>) -> Result<Projection, String> {
    let sections = doc.sections().map_err(|e| format!("section layout: {e}"))?;
    let mut page_sections = Vec::new();
    let mut section_numbering = Vec::new();
    let mut section_line_numbering = Vec::new();
    let mut story_margins = Vec::new();
    let layered = matches!(profile, Profile::Sectioned(..));
    let sectioned = layered
        || matches!(
            profile,
            Profile::DirectFaces {
                sectioned: true,
                ..
            }
        );
    let page = if sectioned {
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
            let columns = if layered {
                equal_columns(section, index)?
            } else {
                None
            };
            if layered {
                section_numbering.push(section_page_numbering(section, index)?);
                section_line_numbering.push(section_line_numbers(section, index)?);
            }
            page_sections.push(SectionPages {
                end: section.body_end,
                spec: page_spec_for_profile(section, index, true, columns.is_some(), layered)?,
                start: section_start(section, index, layered)?,
                columns,
            });
            story_margins.push(section_story_margins(section, index)?);
            start = section.body_end;
        }
        if start != doc.body().len() {
            return Err("section ranges do not cover the body".into());
        }
        if section_numbering
            .iter()
            .copied()
            .any(crate::page_numbers::SectionNumbering::is_custom)
            && page_sections
                .iter()
                .any(|section| section.start != SectionStart::Next)
        {
            return Err("logical page numbering with parity section starts is unsupported".into());
        }
        page_sections
            .first()
            .ok_or("expected at least one section")?
            .spec
    } else {
        let [section] = sections.as_slice() else {
            return Err("expected exactly one section".into());
        };
        section_start(section, 0, false)?;
        page_spec(section, 0, false)?
    };
    let column_section = page_sections
        .iter()
        .position(|section| section.columns.is_some());
    if (!sectioned || column_section.is_some())
        && !doc
            .stories()
            .map_err(|e| format!("section 0: {e}"))?
            .is_empty()
    {
        return Err(match column_section {
            Some(index) => format!(
                "section {index}: two-column flow with header/footer stories is unsupported"
            ),
            None => "section 0: headers and footers are unsupported".into(),
        });
    }
    let body = doc.body();
    let has_line_numbering = section_line_numbering.iter().any(Option::is_some);
    let section_line_numbering = if has_line_numbering {
        let settings = section_line_numbering
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or("mixed numbered and unnumbered sections are unsupported")?;
        if settings
            .iter()
            .any(|setting| setting.restart != settings[0].restart)
        {
            return Err("mixed line-number restart policies are unsupported".into());
        }
        if page_sections
            .iter()
            .any(|section| section.columns.is_some() || section.start != SectionStart::Next)
            || section_numbering
                .iter()
                .copied()
                .any(crate::page_numbers::SectionNumbering::is_custom)
        {
            return Err(
                "line numbering requires single-column NextPage flow without custom page numbering"
                    .into(),
            );
        }
        Some(settings)
    } else {
        None
    };
    let mut face_slots = Vec::new();
    let mut direct_run_fonts = Vec::new();
    let (
        resolved,
        paragraph_spacing,
        checked_links,
        checked_bookmarks,
        checked_comments,
        checked_fields,
        checked_tables,
        checked_images,
        footnotes,
        trailing_page_breaks,
        even_page_stories,
        page_borders,
        section_markers,
        default_tab_interval,
    ) = match profile {
        Profile::Sized(baseline) | Profile::DirectFaces { baseline, .. } => {
            let mut breaks = Vec::new();
            let mut spacing = Vec::new();
            let mut even_stories = false;
            let resolved = if let Profile::DirectFaces {
                primary,
                alternate,
                theme_verified,
                sectioned,
                ..
            } = profile
            {
                let paragraphs = if sectioned {
                    let (paragraphs, even) =
                        resolve_sectioned_direct_font_flow(doc, baseline, primary)
                            .map_err(|e| e.to_string())?;
                    even_stories = even;
                    paragraphs
                } else {
                    resolve_direct_font_faces(doc, baseline, primary).map_err(|e| e.to_string())?
                };
                paragraphs
                    .into_iter()
                    .enumerate()
                    .map(|(index, resolved)| {
                        let slot = match resolved.face.as_deref() {
                            None => 0,
                            Some(name) if name == alternate => 1,
                            Some(name) => {
                                let source = if resolved.theme_face { "theme" } else { "direct" };
                                return Err(format!(
                                    "body block {index}: unknown {source} font {name:?}"
                                ));
                            }
                        };
                        if resolved.theme_face && !theme_verified[usize::from(slot)] {
                            let name = resolved.face.as_deref().unwrap_or(primary);
                            return Err(format!(
                                "body block {index}: supplied font bytes do not verify theme family {name:?}"
                            ));
                        }
                        face_slots.push(slot);
                        direct_run_fonts.push(resolved.run_fonts);
                        spacing.push(resolved.spacing);
                        if let Some(inline) = resolved.trailing_page_break {
                            breaks.push((index, inline));
                        }
                        Ok(resolved.sizes)
                    })
                    .collect::<Result<Vec<_>, _>>()?
            } else {
                resolve_font_sizes(doc, baseline).map_err(|e| e.to_string())?
            };
            if resolved.len() != body.len() {
                return Err("sized source and body projection differ".into());
            }
            (
                resolved,
                spacing,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                breaks,
                even_stories,
                Vec::new(),
                Vec::new(),
                None,
            )
        }
        Profile::Sectioned(baseline, font) => {
            let resolved =
                resolve_sectioned_table_flow(doc, baseline).map_err(|e| e.to_string())?;
            if resolved.paragraphs.len() + resolved.tables.len() != body.len()
                || resolved.paragraph_spacing.len() != resolved.paragraphs.len()
                || resolved.hyperlinks.len() != resolved.paragraphs.len()
                || resolved.stored_inlines.len() != resolved.paragraphs.len()
            {
                return Err("sized source and body projection differ".into());
            }
            if resolved.paragraph_spacing.iter().any(Option::is_some)
                && (has_line_numbering
                    || column_section.is_some()
                    || page_sections
                        .iter()
                        .any(|section| section.start != SectionStart::Next)
                    || !resolved.images.is_empty()
                    || !resolved.ellipses.is_empty()
                    || !resolved.charts.is_empty()
                    || !resolved.labeled_shapes.is_empty()
                    || !resolved.text_boxes.is_empty()
                    || !resolved.fractions.is_empty()
                    || !resolved.tables.is_empty()
                    || !resolved.footnotes.is_empty()
                    || !resolved.trailing_page_breaks.is_empty())
            {
                return Err("unsupported inherited spacing interaction".into());
            }
            let mut drawings: Vec<_> = resolved
                .images
                .into_iter()
                .map(|image| ImageInput {
                    body_index: image.body_index,
                    width: image.width,
                    height: image.height,
                    paint: DrawingPaint::Picture {
                        part_name: image.part_name,
                        format: image.format,
                        bytes: image.bytes,
                        paint_bmp: image.paint_bmp,
                        crop: image.crop,
                        flips: [image.flip_horizontal, image.flip_vertical],
                        rotation_degrees: image.rotation_degrees,
                        link_target: None,
                    },
                })
                .chain(resolved.ellipses.into_iter().map(|ellipse| ImageInput {
                    body_index: ellipse.body_index,
                    width: ellipse.width,
                    height: ellipse.height,
                    paint: DrawingPaint::Ellipse { rgb: ellipse.rgb },
                }))
                .collect();
            for fraction in resolved.fractions {
                let body_index = fraction.body_index;
                drawings.push(
                    crate::math_fractions::prepare(fraction, font)
                        .map_err(|error| format!("body block {body_index}: {error}"))?,
                );
            }
            for chart in resolved.charts {
                let body_index = chart.body_index;
                drawings.push(
                    crate::column_charts::prepare(chart, font)
                        .map_err(|error| format!("body block {body_index}: {error}"))?,
                );
            }
            for shape in resolved.labeled_shapes {
                let body_index = shape.body_index;
                drawings.push(
                    crate::labeled_shapes::prepare(shape, font)
                        .map_err(|error| format!("body block {body_index}: {error}"))?,
                );
            }
            for text_box in resolved.text_boxes {
                let body_index = text_box.body_index;
                drawings.push(
                    crate::text_boxes::prepare(text_box, font)
                        .map_err(|error| format!("body block {body_index}: {error}"))?,
                );
            }
            drawings.sort_unstable_by_key(|drawing| drawing.body_index);
            (
                resolved.paragraphs,
                resolved.paragraph_spacing,
                resolved.hyperlinks,
                resolved.bookmarks,
                resolved.comments,
                resolved.stored_inlines,
                resolved.tables,
                drawings,
                resolved.footnotes,
                resolved.trailing_page_breaks,
                resolved.even_page_stories,
                resolved.page_borders,
                resolved.section_markers,
                resolved.default_tab_interval,
            )
        }
        _ => (
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            false,
            Vec::new(),
            Vec::new(),
            None,
        ),
    };
    let mut sizes = Vec::with_capacity(resolved.len() + checked_tables.len());
    let mut draft_sizes = Vec::with_capacity(sizes.capacity());
    let mut tables = Vec::with_capacity(checked_tables.len());
    let mut images = Vec::with_capacity(checked_images.len());
    let mut checked_tables = checked_tables.into_iter();
    let mut checked_images = checked_images.into_iter().peekable();
    let mut checked_links = checked_links.iter();
    let mut bookmark_projection = BookmarkProjection::new(checked_bookmarks);
    let mut comment_projection = CommentProjection::new(checked_comments);
    let mut bookmark_links = Vec::new();
    let mut checked_fields = checked_fields.iter();
    let mut field_paragraphs = Vec::new();
    let mut control_paragraphs = Vec::new();
    let mut revision_paragraphs = Vec::new();
    let mut resolved = resolved.iter();
    let mut paragraph_spacing = paragraph_spacing.into_iter();
    let mut paragraphs = Vec::with_capacity(body.len());
    let mut links = Vec::with_capacity(body.len());
    let mut colors = if layered {
        Vec::with_capacity(body.len())
    } else {
        Vec::new()
    };
    let mut underlines = Vec::new();
    let mut tab_stops = Vec::new();
    let mut styles = match profile {
        Profile::Plain => Vec::new(),
        _ => Vec::with_capacity(body.len()),
    };
    let mut uncounted_rows = Vec::new();
    for (index, block) in body.iter().enumerate() {
        let contextualize = |e| format!("body block {index}: {e}");
        let paragraph = match block {
            BodyBlock::Paragraph(p) => p,
            BodyBlock::Table(table) => {
                let Profile::Sectioned(baseline, _) = profile else {
                    return Err(contextualize("unsupported table".into()));
                };
                let checked = checked_tables
                    .next()
                    .filter(|t| t.geometry.body_index == index)
                    .ok_or_else(|| {
                        contextualize("raw and typed table projections differ".into())
                    })?;
                tables.push(project_table(table, checked).map_err(contextualize)?);
                // Only the table input paints this slot; surrounding paragraphs,
                // numbering, section ends and edit targets keep their original indices.
                paragraphs.push(String::new());
                colors.push(Vec::new());
                underlines.push(Vec::new());
                tab_stops.push(Vec::new());
                links.push(Vec::new());
                sizes.push(ParagraphSize::uniform(baseline));
                draft_sizes.push(baseline);
                styles.push(FlowStyle::default());
                continue;
            }
            BodyBlock::ContentControl(_) => {
                return Err(format!("body block {index}: unsupported content control"));
            }
            BodyBlock::Opaque(name) => {
                return Err(format!("body block {index}: unsupported element {name}"));
            }
            _ => return Err(format!("body block {index}: unsupported block")),
        };
        let metrics = resolved.next();
        let spacing = paragraph_spacing.next().flatten();
        if profile.uses_resolved_sizes() && metrics.is_none() {
            return Err(contextualize(
                "sized source and body projection differ".into(),
            ));
        }
        if let Profile::Sectioned(baseline, _) = profile
            && checked_images
                .peek()
                .is_some_and(|image| image.body_index == index)
        {
            let mut image = checked_images.next().unwrap();
            match (checked_links.next().map(Vec::as_slice), &mut image.paint) {
                (Some([]), _) => {}
                (
                    Some(
                        [
                            ResolvedBodyHyperlink {
                                inline_index: 0,
                                run_count: 1,
                                has_tab: false,
                                target: ResolvedHyperlinkTarget::External { url, .. },
                            },
                        ],
                    ),
                    DrawingPaint::Picture { link_target, .. },
                ) => *link_target = Some(url.clone()),
                _ => return Err(contextualize("picture hyperlink projections differ".into())),
            }
            if !checked_fields.next().is_some_and(Vec::is_empty) {
                return Err(contextualize(
                    "image paragraphs cannot contain stored inlines".into(),
                ));
            }
            images.push(image);
            // As for tables, only the non-text item paints this source slot.
            paragraphs.push(String::new());
            colors.push(Vec::new());
            underlines.push(Vec::new());
            tab_stops.push(Vec::new());
            links.push(Vec::new());
            sizes.push(ParagraphSize::uniform(baseline));
            draft_sizes.push(baseline);
            styles.push(FlowStyle::default());
            continue;
        }
        let mut style = paragraph_style(paragraph, profile, spacing).map_err(contextualize)?;
        let suppressed = matches!(
            paragraph.layout.get(&LayoutField::SuppressLineNumbers),
            Some(LayoutValue::Boolean(true))
        );
        if suppressed && !has_line_numbering {
            return Err(contextualize(
                "unsupported paragraph suppressLineNumbers".into(),
            ));
        }
        let section_marker = has_line_numbering && section_markers.binary_search(&index).is_ok();
        if has_line_numbering && (suppressed || section_marker) {
            uncounted_rows.push(index);
        }
        if has_line_numbering && style.align == FlowAlign::Justify {
            return Err(contextualize(
                "justification with line numbering is unsupported".into(),
            ));
        }
        if column_section.is_some() && style.align == FlowAlign::Justify {
            return Err(contextualize(
                "justification with two-column flow is unsupported".into(),
            ));
        }
        if column_section.is_some()
            && doc
                .paragraph_numbering(&paragraph.anchor)
                .map_err(|e| contextualize(e.to_string()))?
                .is_some()
        {
            return Err(contextualize(
                "numbering with two-column flow is unsupported".into(),
            ));
        }
        if index.checked_sub(1).is_some_and(|previous| {
            trailing_page_breaks
                .binary_search_by_key(&previous, |&(body, _)| body)
                .is_ok()
        }) {
            style.page_break_before = true;
        }
        let break_index = trailing_page_breaks
            .binary_search_by_key(&index, |&(body, _)| body)
            .ok()
            .map(|slot| trailing_page_breaks[slot].1);
        let ordinary_metrics;
        let mut paragraph_metrics = metrics;
        let mut run_fonts = direct_run_fonts.get(index).map(Vec::as_slice);
        let inlines = if let Some(break_index) = break_index {
            let mismatch =
                || contextualize("raw and typed inline page break projections differ".into());
            let Some((ImportedInlineNode::Run(last), text)) =
                paragraph.inline_structure.split_last()
            else {
                return Err(mismatch());
            };
            let sizes = metrics.ok_or_else(mismatch)?;
            if text.len() != break_index
                || sizes.run_sizes.len() != break_index + 1
                || !matches!(
                    last.items.as_slice(),
                    [ImportedInline::Break(BreakType::Page)]
                )
            {
                return Err(mismatch());
            }
            if let Some(fonts) = run_fonts {
                let Some((None, ordinary_fonts)) = fonts.split_last() else {
                    return Err(mismatch());
                };
                if ordinary_fonts.len() != break_index {
                    return Err(mismatch());
                }
                run_fonts = Some(ordinary_fonts);
            }
            ordinary_metrics = ResolvedParagraphSizes {
                default_size: sizes.default_size,
                run_sizes: sizes.run_sizes[..break_index].to_vec(),
                language: sizes.language,
            };
            paragraph_metrics = Some(&ordinary_metrics);
            text
        } else {
            &paragraph.inline_structure
        };
        let mut link_spans = Vec::new();
        let (text, size) = if layered {
            // The sectioned opener validates and projects numbering after
            // the guarded text/size projection, before composing geometry.
            let mut spans = Vec::new();
            let mut underline_spans = Vec::new();
            let has_direct_tabs = inlines.iter().any(|node| {
                matches!(node, ImportedInlineNode::Run(run) if run.items.iter().any(|item| matches!(item, ImportedInline::Tab)))
            });
            let stops = match (
                paragraph.layout.get(&LayoutField::TabStops),
                default_tab_interval.filter(|_| has_direct_tabs),
            ) {
                (Some(LayoutValue::Tabs(tabs)), _) => tabs
                    .iter()
                    .map(|tab| {
                        let alignment = match tab.alignment.as_str() {
                            "left" => TabAlignment::Left,
                            "center" => TabAlignment::Center,
                            "right" => TabAlignment::Right,
                            "decimal" => TabAlignment::Decimal,
                            _ => return Err("unsupported explicit tab alignment".into()),
                        };
                        Ok(TabStop {
                            position: layout_measure(tab.position, "explicit tab stop")?,
                            alignment,
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(contextualize)?,
                (None, Some(twips)) => {
                    if break_index.is_some() || !inlines.iter().all(|node| {
                        matches!(node, ImportedInlineNode::Run(run) if run.items.iter().all(|item| {
                            matches!(item, ImportedInline::Text(_) | ImportedInline::Tab)
                        }))
                    }) {
                        return Err(contextualize("default tabs require ordinary direct text and tab runs".into()));
                    }
                    vec![TabStop::periodic_left(twips)]
                }
                _ => Vec::new(),
            };
            let guarded = checked_links.next().ok_or_else(|| {
                contextualize("raw and typed hyperlink projections differ".into())
            })?;
            let has_bookmark_markers = bookmark_projection.paragraph_has_markers(index);
            let fields = checked_fields.next().ok_or_else(|| {
                contextualize("raw and typed stored inline projections differ".into())
            })?;
            if let Some(field) = fields.iter().find(|field| field.kind != StoredInlineKind::Control) {
                field_paragraphs.push((index, field.kind));
            }
            if fields.iter().any(|field| field.kind == StoredInlineKind::Control) {
                control_paragraphs.push(index);
            }
            if paragraph
                .inline_structure
                .iter()
                .any(|node| matches!(node, ImportedInlineNode::Revision(_)))
            {
                revision_paragraphs.push(index);
            }
            let note = footnotes.binary_search_by_key(&index, |note| note.body_index).ok();
            if style.align == FlowAlign::Justify
                && (!stops.is_empty()
                    || !guarded.is_empty()
                    || has_bookmark_markers
                    || !fields.is_empty()
                    || note.is_some()
                    || break_index.is_some()
                    || !paragraph.inline_structure.iter().all(|node| {
                        matches!(node, ImportedInlineNode::Run(run)
                            if run.format == (RunFormat {
                                size: run.format.size,
                                ..RunFormat::default()
                            }) && run.items.iter().all(|item| matches!(item,
                                ImportedInline::Text(_)
                                | ImportedInline::Break(BreakType::Line | BreakType::TextWrapping))))
                    }))
            {
                return Err(contextualize(
                    "justification requires ordinary sized text and line breaks".into(),
                ));
            }
            let inlines = if let Some(note) = note.map(|i| &footnotes[i]) {
                if break_index.is_some() {
                    return Err(contextualize("raw and typed inline page break projections differ".into()));
                }
                let Some((ImportedInlineNode::Run(reference), text)) = inlines.split_last() else {
                    return Err(contextualize("raw and typed footnote reference differ".into()));
                };
                if text.len() != note.inline_index
                    || !matches!(reference.items.as_slice(), [ImportedInline::NoteReference { kind: rocx::NoteKind::Footnote, id }] if id == &note.source_id)
                    || style.align != FlowAlign::Left || style.left != 0 || style.right != 0 || style.first_line != 0
                    || !stops.is_empty()
                    || doc.paragraph_numbering(&paragraph.anchor).map_err(|e| contextualize(e.to_string()))?.is_some()
                {
                    return Err(contextualize("footnote reference requires unnumbered, unindented left-aligned text in the guarded profile".into()));
                }
                text
            } else {
                inlines
            };
            let projected = project_body_runs(
                inlines,
                paragraph_metrics,
                Some(&mut spans),
                Some(&mut underline_spans),
                Some(ParagraphLinks {
                    paragraph: index,
                    guarded,
                    external: &mut link_spans,
                    bookmarks: &mut bookmark_links,
                }),
                fields,
                RunPolicy {
                    allow_tabs: !stops.is_empty(),
                    bookmarks: has_bookmark_markers.then_some((&mut bookmark_projection, index)),
                    comments: Some((&mut comment_projection, index)),
                    ..RunPolicy::default()
                },
            );
            if !stops.is_empty()
                && (style.align != FlowAlign::Left
                    || style.left != 0
                    || style.right != 0
                    || style.first_line != 0
                    || !spans.is_empty()
                    || !underline_spans.is_empty()
                    || guarded.first().is_some_and(|link| guarded.len() != 1 || !link.has_tab)
                    || doc
                        .paragraph_numbering(&paragraph.anchor)
                        .map_err(|e| contextualize(e.to_string()))?
                        .is_some())
            {
                let mode = if stops[0].alignment == TabAlignment::PeriodicLeft {
                    "default"
                } else {
                    "explicit"
                };
                return Err(contextualize(format!(
                    "{mode} tabs require undecorated, unindented, unnumbered left-aligned text"
                )));
            }
            colors.push(spans);
            underlines.push(underline_spans);
            tab_stops.push(stops);
            projected
        } else {
            paragraph_text(doc, paragraph, inlines, paragraph_metrics, run_fonts)
        }
        .map_err(contextualize)?;
        if has_line_numbering && ((text.is_empty() && !section_marker) || text.contains('\n')) {
            return Err(contextualize(
                "line numbering does not support authored empty paragraphs or hard line breaks"
                    .into(),
            ));
        }
        paragraphs.push(text);
        links.push(link_spans);
        if let Some(size) = size {
            sizes.push(size);
        }
        if let Some(metrics) = metrics {
            draft_sizes.push(match metrics.run_sizes.as_slice() {
                [size] => *size,
                _ => metrics.default_size,
            });
        }
        if profile != Profile::Plain {
            styles.push(style);
        }
    }
    if checked_images.next().is_some() {
        return Err("raw and typed inline image projections differ".into());
    }
    let bookmarks = bookmark_projection.finish()?;
    let comment_ranges = comment_projection.finish()?;
    if has_line_numbering
        && (page_borders.iter().any(Option::is_some)
            || even_page_stories
            || story_margins.iter().any(|margins| margins.title_page)
            || !tables.is_empty()
            || !images.is_empty()
            || !footnotes.is_empty()
            || !bookmarks.is_empty()
            || !field_paragraphs.is_empty()
            || !control_paragraphs.is_empty()
            || !revision_paragraphs.is_empty()
            || !trailing_page_breaks.is_empty()
            || links.iter().any(|spans| !spans.is_empty())
            || colors.iter().any(|spans| !spans.is_empty())
            || underlines.iter().any(|spans| !spans.is_empty())
            || tab_stops.iter().any(|stops| !stops.is_empty())
            || styles
                .iter()
                .any(|style| style.keep_next || style.keep_lines || style.widow_control))
    {
        return Err("unsupported line-numbering interaction".into());
    }
    if let Some(index) = column_section
        && (page_sections
            .iter()
            .any(|section| section.start != SectionStart::Next)
            || page_borders.iter().any(Option::is_some)
            || even_page_stories
            || !tables.is_empty()
            || !images.is_empty()
            || !footnotes.is_empty()
            || !bookmarks.is_empty()
            || !field_paragraphs.is_empty()
            || !control_paragraphs.is_empty()
            || !revision_paragraphs.is_empty()
            || links.iter().any(|links| !links.is_empty())
            || colors.iter().any(|colors| !colors.is_empty())
            || underlines.iter().any(|spans| !spans.is_empty())
            || tab_stops.iter().any(|stops| !stops.is_empty())
            || styles.iter().any(|style| {
                style.page_break_before
                    || style.keep_next
                    || style.keep_lines
                    || style.widow_control
            }))
    {
        return Err(format!(
            "section {index}: unsupported two-column flow interaction"
        ));
    }
    match profile {
        Profile::Plain => verify_plain_flow(doc),
        Profile::Direct => verify_direct_flow(doc),
        Profile::Sized(_) | Profile::DirectFaces { .. } | Profile::Sectioned(..) => Ok(()),
    }
    .map_err(|e| e.to_string())?;
    Ok(Projection {
        text: paragraphs,
        page,
        styles,
        sizes,
        face_slots,
        colors,
        underlines,
        tab_stops,
        field_paragraphs,
        control_paragraphs,
        revision_paragraphs,
        page_break_paragraphs: trailing_page_breaks
            .into_iter()
            .map(|(body, _)| body)
            .collect(),
        links,
        bookmarks,
        bookmark_links,
        comment_ranges,
        draft_sizes,
        sections: page_sections,
        section_numbering,
        line_numbering: section_line_numbering.map(|sections| LineNumbering {
            sections,
            uncounted_rows,
        }),
        page_borders,
        story_margins,
        even_page_stories,
        tables,
        images,
        footnotes,
    })
}

fn project_table(
    table: &ImportedTable,
    checked: ResolvedFixedGridTable,
) -> Result<TableInput, String> {
    let ResolvedFixedGridTable {
        geometry,
        rows,
        row_spans,
        numbering,
    } = checked;
    let widths = grid_widths(&geometry.columns_twips)?;
    if table.children.len() != rows.len()
        || rows.len() != row_spans.len()
        || rows.len() != numbering.len()
        || rows.len() != geometry.row_split.len()
    {
        return Err("raw and typed table row counts differ".into());
    }
    let rows = table
        .children
        .iter()
        .zip(rows)
        .zip(row_spans)
        .zip(numbering)
        .enumerate()
        .map(|(r, (((row, metrics), row_spans), numbering))| {
            let ImportedTableChild::Row(row) = row else {
                return Err(format!("table row {r}: expected a direct row"));
            };
            if row.children.len() != metrics.len()
                || metrics.len() != row_spans.len()
                || metrics.len() != numbering.len()
            {
                return Err(format!("table row {r}: raw and typed cell counts differ"));
            }
            let mut column = 0_usize;
            let cells = row
                .children
                .iter()
                .zip(metrics)
                .zip(row_spans)
                .zip(numbering)
                .enumerate()
                .map(|(c, (((cell, metrics), row_span), numbering))| {
                    let context = |e| format!("table row {r} cell {c}: {e}");
                    let ImportedRowChild::Cell(cell) = cell else {
                        return Err(context("expected a direct cell".into()));
                    };
                    let expected_merge = match row_span {
                        0 => Some("continue"),
                        1 => None,
                        _ => Some("restart"),
                    };
                    if cell.vertical_merge.as_deref() != expected_merge {
                        return Err(context("raw and typed vertical merges differ".into()));
                    }
                    let span = cell.grid_span.unwrap_or(1) as usize;
                    let end = column
                        .checked_add(span)
                        .ok_or_else(|| context("grid span overflows".into()))?;
                    let covered = widths
                        .get(column..end)
                        .filter(|covered| !covered.is_empty())
                        .ok_or_else(|| context("grid span does not match resolved row".into()))?;
                    let width = covered.iter().sum();
                    column = end;
                    let inlines = cell
                        .inline_structure(0)
                        .filter(|_| cell.blocks.len() == 1)
                        .ok_or_else(|| context("expected one direct paragraph".into()))?;
                    let (text, size) =
                        project_runs(inlines, Some(&metrics), None).map_err(context)?;
                    Ok(CellInput {
                        text,
                        numbering,
                        size: size.ok_or_else(|| context("missing resolved cell size".into()))?,
                        face_spans: Vec::new(),
                        style: FlowStyle::default(),
                        has_other_run_sizes: metrics
                            .run_sizes
                            .iter()
                            .any(|&size| size != metrics.default_size),
                        width,
                        row_span,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            if column != widths.len() {
                return Err(format!(
                    "table row {r}: typed cells do not cover the resolved grid"
                ));
            }
            Ok(cells)
        })
        .collect::<Result<_, _>>()?;
    table_input(geometry, &widths, rows)
}

pub(crate) fn project_weighted_table(
    geometry: FixedGridTable,
    cells: Vec<Vec<ResolvedWeightedCell>>,
) -> Result<TableInput, String> {
    let widths = grid_widths(&geometry.columns_twips)?;
    let rows = cells
        .into_iter()
        .map(|cells| {
            if cells.len() != widths.len() {
                return Err("weighted row does not cover its fixed grid".into());
            }
            cells
                .into_iter()
                .zip(&widths)
                .map(|(cell, &width)| {
                    let mut face_spans = Vec::new();
                    if !cell.bold_ranges.is_empty() {
                        let end =
                            u32::try_from(cell.text.len()).map_err(|_| "too many cell scalars")?;
                        let mut offset = 0;
                        for range in cell.bold_ranges {
                            if range.start > offset {
                                face_spans.push(crate::FaceSpan {
                                    end: range.start,
                                    slot: 0,
                                });
                            }
                            face_spans.push(crate::FaceSpan {
                                end: range.end,
                                slot: 1,
                            });
                            offset = range.end;
                        }
                        if offset < end {
                            face_spans.push(crate::FaceSpan { end, slot: 0 });
                        }
                    }
                    let mut style = FlowStyle::default();
                    apply_resolved_spacing(&mut style, cell.spacing)?;
                    Ok(CellInput {
                        text: cell.text,
                        numbering: None,
                        size: ParagraphSize {
                            language: cell.language,
                            ..ParagraphSize::uniform(12 * 64)
                        },
                        face_spans,
                        style,
                        has_other_run_sizes: false,
                        width,
                        row_span: 1,
                    })
                })
                .collect()
        })
        .collect::<Result<_, String>>()?;
    table_input(geometry, &widths, rows)
}

fn table_input(
    geometry: FixedGridTable,
    widths: &[i32],
    rows: Vec<Vec<CellInput>>,
) -> Result<TableInput, String> {
    let align = match geometry.alignment {
        None | Some(TableAlignment::Left) => FlowAlign::Left,
        Some(TableAlignment::Center) => FlowAlign::Center,
        Some(TableAlignment::Right) => FlowAlign::Right,
        Some(_) => return Err("unsupported fixed-grid table alignment".into()),
    };
    let margins = geometry.margins;
    let margins = [
        unsigned_layout_measure(margins.top, "top cell margin")?,
        unsigned_layout_measure(margins.right, "right cell margin")?,
        unsigned_layout_measure(margins.bottom, "bottom cell margin")?,
        unsigned_layout_measure(margins.left, "left cell margin")?,
    ];
    Ok(TableInput {
        body_index: geometry.body_index,
        width: widths.iter().sum(),
        align,
        header_rows: geometry.header_rows,
        row_minimum: geometry
            .row_minimum_twips
            .into_iter()
            .map(|value| unsigned_layout_measure(value, "minimum table row height"))
            .collect::<Result<_, _>>()?,
        row_exact: geometry
            .row_exact_twips
            .into_iter()
            .map(|value| {
                value
                    .map(|value| unsigned_layout_measure(value, "exact table row height"))
                    .transpose()
            })
            .collect::<Result<_, _>>()?,
        row_split: geometry.row_split,
        margins,
        rows,
    })
}

fn grid_widths(columns_twips: &[u32]) -> Result<Vec<i32>, String> {
    let mut edge_twips = 0_u32;
    let mut edge = 0;
    columns_twips
        .iter()
        .map(|&width| {
            edge_twips = edge_twips
                .checked_add(width)
                .ok_or("table width exceeds source range")?;
            // Convert edges rather than individual columns so rounding preserves total width.
            let next = unsigned_layout_measure(edge_twips, "table grid edge")?;
            let width = next - edge;
            edge = next;
            Ok(width)
        })
        .collect()
}

fn unsigned_layout_measure(twips: u32, name: &str) -> Result<i32, String> {
    layout_measure(
        i32::try_from(twips).map_err(|_| format!("{name} exceeds layout range"))?,
        name,
    )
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

fn section_start(
    section: &ImportedSection,
    index: usize,
    parity: bool,
) -> Result<SectionStart, String> {
    if section.section_type_xml.is_none() {
        return Ok(SectionStart::Next);
    }
    match section.section_type {
        Some(rocx::SectionType::NextPage) => Ok(SectionStart::Next),
        Some(rocx::SectionType::OddPage) if parity && index != 0 => Ok(SectionStart::Odd),
        Some(rocx::SectionType::EvenPage) if parity && index != 0 => Ok(SectionStart::Even),
        _ => Err(format!("section {index}: unsupported section type")),
    }
}

fn page_spec(section: &ImportedSection, index: usize, sectioned: bool) -> Result<PageSpec, String> {
    page_spec_for_profile(section, index, sectioned, false, false)
}

fn section_page_numbering(
    section: &ImportedSection,
    index: usize,
) -> Result<crate::page_numbers::SectionNumbering, String> {
    use LayoutField::{PageFormat, PageStart};
    use LayoutValue::{Integer, Token};
    let lower_roman = match section.layout.get(&PageFormat) {
        None => false,
        Some(Token(format)) if format == "decimal" => false,
        Some(Token(format)) if format == "lowerRoman" => true,
        _ => return Err(format!("section {index}: unsupported pageFormat")),
    };
    let restart = match section.layout.get(&PageStart) {
        None => None,
        Some(Integer(number)) if *number > 0 => Some(*number as u32),
        _ => return Err(format!("section {index}: unsupported pageStart")),
    };
    Ok(crate::page_numbers::SectionNumbering {
        restart,
        lower_roman,
    })
}

fn section_line_numbers(
    section: &ImportedSection,
    index: usize,
) -> Result<Option<SectionLineNumbering>, String> {
    use LayoutField::{LineCountBy, LineDistance, LineRestart, LineStart};
    use LayoutValue::{Integer, Token};
    let fields =
        [LineStart, LineCountBy, LineDistance, LineRestart].map(|field| section.layout.get(&field));
    let [
        Some(Integer(start @ 0..=32767)),
        Some(Integer(count_by @ 1..=100)),
        Some(Integer(distance)),
        Some(Token(restart)),
    ] = fields
    else {
        return if fields == [None; 4] {
            Ok(None)
        } else {
            Err(format!(
                "section {index}: incomplete or unsupported line numbering"
            ))
        };
    };
    let restart = match restart.as_str() {
        "newPage" => Restart::Page,
        "newSection" => Restart::Section,
        "continuous" => Restart::Continuous,
        _ => return Err(format!("section {index}: unsupported lineRestart")),
    };
    let distance = layout_measure(*distance, "lineDistance")
        .map_err(|error| format!("section {index}: {error}"))?;
    if distance <= 0 {
        return Err(format!("section {index}: expected positive lineDistance"));
    }
    Ok(Some(SectionLineNumbering {
        start: *start as u32,
        count_by: *count_by as u32,
        distance,
        restart,
    }))
}

fn equal_columns(
    section: &ImportedSection,
    index: usize,
) -> Result<Option<crate::EqualColumns>, String> {
    use LayoutField::{ColumnCount, ColumnSeparator, ColumnSpace};
    use LayoutValue::{Boolean, Integer};
    if section.layout.get(&ColumnCount) != Some(&Integer(2)) {
        return Ok(None);
    }
    let Some(Integer(space)) = section.layout.get(&ColumnSpace) else {
        return Err(format!(
            "section {index}: two-column flow requires explicit columnSpace"
        ));
    };
    let gap =
        layout_measure(*space, "columnSpace").map_err(|err| format!("section {index}: {err}"))?;
    Ok(Some(crate::EqualColumns {
        gap,
        separator: section.layout.get(&ColumnSeparator) == Some(&Boolean(true)),
    }))
}

fn page_spec_for_profile(
    section: &ImportedSection,
    index: usize,
    sectioned: bool,
    two_columns: bool,
    layered_section: bool,
) -> Result<PageSpec, String> {
    use LayoutField::*;
    use LayoutValue::{Boolean, Integer, Token};
    let no_grid = matches!(section.layout.get(&GridMode), Some(Token(mode)) if mode == "default");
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
            (ColumnCount, Integer(2)) => two_columns,
            // Character spacing has no effect with an explicitly disabled grid.
            (GridCharSpace, Integer(_)) => no_grid,
            (ColumnSeparator | TitlePage | Bidi | RtlGutter, Boolean(false)) => true,
            (ColumnSeparator, Boolean(true)) => two_columns,
            (TitlePage, Boolean(true)) => sectioned,
            // The raw gate requires the exact element shape. No page fields are evaluated.
            (PageFormat, Token(token)) => {
                sectioned && (token == "decimal" || layered_section && token == "lowerRoman")
            }
            (PageStart, Integer(start)) => layered_section && *start > 0,
            (LineNumbering | LineStart | LineCountBy | LineDistance | LineRestart, _) => {
                layered_section
            }
            // The sectioned raw bridge checks every edge and carries paint separately.
            (
                BorderOffset | BorderDisplay | BorderZOrder | BorderTop | BorderLeft | BorderBottom
                | BorderRight,
                _,
            ) => sectioned,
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

fn paragraph_style(
    paragraph: &ImportedParagraph,
    profile: Profile<'_>,
    spacing: Option<ResolvedParagraphSpacing>,
) -> Result<FlowStyle, String> {
    use LayoutField::*;
    use LayoutValue::{Boolean, Integer, Token};
    if paragraph.mark_revision.is_some() {
        return Err("unsupported paragraph mark revision".into());
    }
    let align = match (profile, paragraph.alignment_xml.as_deref()) {
        (_, None | Some("left")) => FlowAlign::Left,
        (
            Profile::Sectioned(..)
            | Profile::DirectFaces {
                sectioned: true, ..
            },
            Some("start"),
        ) if paragraph.layout.get(&ParagraphBidi) == Some(&Boolean(false)) => FlowAlign::Left,
        (_, Some("center")) if profile != Profile::Plain => FlowAlign::Center,
        (_, Some("right")) if profile != Profile::Plain => FlowAlign::Right,
        (Profile::Sectioned(..), Some("both")) => FlowAlign::Justify,
        (Profile::Plain, _) => return Err("unsupported paragraph alignment (expected left)".into()),
        (_, _) => {
            return Err("unsupported paragraph alignment (expected left, center, or right)".into());
        }
    };
    let mut style = FlowStyle {
        align,
        ..FlowStyle::default()
    };
    if let Some(spacing) = spacing {
        apply_resolved_spacing(&mut style, spacing)?;
    }
    for (&field, value) in &paragraph.layout {
        match (field, value) {
            (SpaceBefore | SpaceAfter | LineHeight | LineRule, _) if spacing.is_some() => (),
            (Alignment, Token(token)) if paragraph.alignment_xml.as_deref() == Some(token) => (),
            (StyleId, Token(_)) if profile.uses_resolved_sizes() => {}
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
            (LineHeight, Integer(twips))
                if profile != Profile::Plain
                    && matches!(paragraph.layout.get(&LineRule), Some(Token(rule)) if rule == "atLeast") =>
            {
                style.line_minimum = layout_measure(*twips, "paragraph minimum line height")?;
            }
            (LineRule, Token(rule))
                if profile != Profile::Plain
                    && rule == "atLeast"
                    && matches!(paragraph.layout.get(&LineHeight), Some(Integer(height)) if *height > 0) =>
                {}
            (LineHeight, Integer(height))
                if matches!(profile, Profile::Sized(_))
                    && *height >= 240
                    && matches!(paragraph.layout.get(&LineRule), Some(Token(rule)) if rule == "auto") =>
            {
                style.line_multiplier = (*height != 240).then_some(*height);
            }
            (LineRule, Token(rule))
                if matches!(profile, Profile::Sized(_))
                    && rule == "auto"
                    && matches!(paragraph.layout.get(&LineHeight), Some(Integer(height)) if *height >= 240) =>
                {}
            (TabStops, LayoutValue::Tabs(_)) if matches!(profile, Profile::Sectioned(..)) => (),
            (SuppressLineNumbers, Boolean(true)) if matches!(profile, Profile::Sectioned(..)) => (),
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

pub(crate) fn apply_resolved_spacing(
    style: &mut FlowStyle,
    spacing: ResolvedParagraphSpacing,
) -> Result<(), String> {
    style.before = layout_measure(spacing.before_twips.unwrap_or(0), "paragraph spaceBefore")?;
    style.after = layout_measure(spacing.after_twips.unwrap_or(0), "paragraph spaceAfter")?;
    match spacing.line {
        Some(ResolvedLineSpacing::Auto(height)) if height != 240 => {
            style.line_multiplier = Some(height);
        }
        Some(ResolvedLineSpacing::Minimum(twips)) => {
            style.line_minimum = layout_measure(twips, "paragraph minimum line height")?;
        }
        _ => {}
    }
    Ok(())
}

fn paragraph_text(
    doc: &ImportedDocument,
    paragraph: &ImportedParagraph,
    inlines: &[ImportedInlineNode],
    metrics: Option<&ResolvedParagraphSizes>,
    run_fonts: Option<&[Option<String>]>,
) -> Result<(String, Option<ParagraphSize>), String> {
    let projected = project_body_runs(
        inlines,
        metrics,
        None,
        None,
        None,
        &[],
        RunPolicy {
            run_fonts,
            ..RunPolicy::default()
        },
    )?;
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
    colors: Option<&mut Vec<ColorSpan>>,
) -> Result<(String, Option<ParagraphSize>), String> {
    project_runs_with_fonts(inlines, metrics, colors, None, &[], None)
}

pub(crate) fn project_runs_with_fonts(
    inlines: &[ImportedInlineNode],
    metrics: Option<&ResolvedParagraphSizes>,
    colors: Option<&mut Vec<ColorSpan>>,
    run_fonts: Option<&[Option<String>]>,
    stored_inlines: &[ResolvedStoredInline],
    links: Option<(&[ResolvedBodyHyperlink], &mut Vec<LinkSpan>)>,
) -> Result<(String, Option<ParagraphSize>), String> {
    let mut bookmarks = Vec::new();
    let text = project_body_runs(
        inlines,
        metrics,
        colors,
        None,
        links.map(|(guarded, external)| ParagraphLinks {
            paragraph: 0,
            guarded,
            external,
            bookmarks: &mut bookmarks,
        }),
        stored_inlines,
        RunPolicy {
            run_fonts,
            ..RunPolicy::default()
        },
    )?;
    if !bookmarks.is_empty() {
        return Err("bookmark links are not part of story paint".into());
    }
    Ok(text)
}

enum TextRun<'a> {
    Ordinary(&'a rocx::editor::ImportedRun),
    Stored {
        text: &'a str,
        direct_runs: usize,
        kind: StoredInlineKind,
        colors: &'a [StoredColor],
    },
}

fn push_color(colors: &mut Vec<ColorSpan>, start: u32, end: u32, rgb: [u8; 3]) {
    if let Some(previous) = colors
        .last_mut()
        .filter(|span| span.end == start && span.rgb == rgb)
    {
        previous.end = end;
    } else {
        colors.push(ColorSpan { start, end, rgb });
    }
}

#[derive(Default)]
struct RunPolicy<'a> {
    allow_tabs: bool,
    run_fonts: Option<&'a [Option<String>]>,
    bookmarks: Option<(&'a mut BookmarkProjection, usize)>,
    comments: Option<(&'a mut CommentProjection, usize)>,
}

struct ParagraphLinks<'a> {
    paragraph: usize,
    guarded: &'a [ResolvedBodyHyperlink],
    external: &'a mut Vec<LinkSpan>,
    bookmarks: &'a mut Vec<BookmarkLinkSpan>,
}

fn project_body_runs(
    inlines: &[ImportedInlineNode],
    metrics: Option<&ResolvedParagraphSizes>,
    mut colors: Option<&mut Vec<ColorSpan>>,
    mut underlines: Option<&mut Vec<UnderlineSpan>>,
    mut links: Option<ParagraphLinks<'_>>,
    fields: &[ResolvedStoredInline],
    mut policy: RunPolicy<'_>,
) -> Result<(String, Option<ParagraphSize>), String> {
    let mut text = String::new();
    let mut spans: Vec<SizeSpan> = Vec::new();
    let mut end = 0u32;
    let allow_revisions = links.is_some();
    let mut guarded = links
        .as_ref()
        .map_or(&[][..], |links| links.guarded)
        .iter()
        .peekable();
    let mut fields = fields.iter().peekable();
    const SIZE_MISMATCH: &str = "resolved run sizes differ from the paragraph projection";
    const FONT_MISMATCH: &str = "raw and typed direct font declarations differ";
    const LINK_MISMATCH: &str = "raw and typed hyperlink projections differ";
    const FIELD_MISMATCH: &str = "raw and typed stored inline projections differ";
    let mut run_count = 0;
    let mut project_run = |fragment: TextRun<'_>, linked: bool, end: &mut u32| {
        let first_byte = text.len();
        let (size, rgb, underline, cached_colors) = match fragment {
            TextRun::Stored {
                text: stored,
                direct_runs,
                kind,
                colors: cached_colors,
            } => {
                // Only the explicit multiline control guard emits LF,
                // and only for a source w:br, not a raw character in w:t.
                if stored
                    .chars()
                    .any(|c| c.is_control() && !(kind == StoredInlineKind::Control && c == '\n'))
                {
                    return Err("unsupported control character in stored inline text".into());
                }
                // The size resolver counts all direct field runs. The cache
                // itself paints using paragraph defaults, like simple fields.
                run_count += direct_runs;
                text.push_str(stored);
                (
                    Some(metrics.ok_or(SIZE_MISMATCH)?.default_size),
                    None,
                    None,
                    cached_colors,
                )
            }
            TextRun::Ordinary(run) => {
                let index = run_count;
                run_count += 1;
                let size = metrics
                    .map(|m| m.run_sizes.get(index).copied().ok_or(SIZE_MISMATCH))
                    .transpose()?;
                let rgb = match run.format.color {
                    Some(Color::Rgb(rgb)) if colors.is_some() => Some(rgb),
                    _ => None,
                };
                let font = policy
                    .run_fonts
                    .map(|fonts| fonts.get(index).ok_or(FONT_MISMATCH))
                    .transpose()?
                    .cloned()
                    .flatten();
                if policy.run_fonts.is_some() && run.format.font != font {
                    return Err(format!("run {index}: {FONT_MISMATCH}"));
                }
                let expected_format = RunFormat {
                    size: metrics.and(run.format.size),
                    font,
                    color: rgb.map(Color::Rgb),
                    underline: run.format.underline.filter(|value| {
                        underlines.is_some() && size.is_some() && *value == Underline::Single
                    }),
                    ..RunFormat::default()
                };
                if run.has_opaque_formatting
                    || run.property_revision.is_some()
                    || run.hidden.is_some()
                    || run.format != expected_format
                {
                    return Err(format!("run {index}: unsupported run formatting"));
                }
                for item in &run.items {
                    match item {
                        ImportedInline::Text(s) if !s.chars().any(char::is_control) => {
                            text.push_str(s)
                        }
                        ImportedInline::Break(BreakType::Line | BreakType::TextWrapping) => {
                            text.push('\n');
                        }
                        ImportedInline::Tab if policy.allow_tabs => text.push('\t'),
                        _ => return Err(format!("run {index}: unsupported run content")),
                    }
                }
                (size, rgb, expected_format.underline, &[][..])
            }
        };
        if text.len() != first_byte && (size.is_some() || colors.is_some() || linked) {
            let start = *end;
            *end = u32::try_from(text[first_byte..].chars().count())
                .ok()
                .and_then(|count| end.checked_add(count))
                .ok_or("too many scalars")?;
            if let Some(size) = size {
                if let Some(previous) = spans.last_mut().filter(|span| span.size == size) {
                    previous.end = *end;
                } else {
                    spans.push(SizeSpan { end: *end, size });
                }
            }
            if let (Some(colors), Some(rgb)) = (colors.as_deref_mut(), rgb) {
                push_color(colors, start, *end, rgb);
            }
            if !cached_colors.is_empty() {
                let colors = colors.as_deref_mut().ok_or(FIELD_MISMATCH)?;
                for color in cached_colors {
                    if color.start >= color.end || color.end > *end - start {
                        return Err(FIELD_MISMATCH.into());
                    }
                    push_color(colors, start + color.start, start + color.end, color.rgb);
                }
            }
            if let (Some(underlines), Some(size), Some(Underline::Single)) =
                (underlines.as_deref_mut(), size, underline)
            {
                if let Some(previous) = underlines
                    .last_mut()
                    .filter(|span| span.end == start && span.size == size && span.rgb == rgb)
                {
                    previous.end = *end;
                } else {
                    underlines.push(UnderlineSpan {
                        start,
                        end: *end,
                        size,
                        rgb,
                    });
                }
            }
        }
        Ok(())
    };
    let mut inlines = inlines.iter().enumerate();
    while let Some((index, node)) = inlines.next() {
        let checked = guarded.next_if(|link| link.inline_index == index);
        if let Some(marker) = policy
            .comments
            .as_mut()
            .and_then(|(projection, paragraph)| projection.consume(*paragraph, index, end))
        {
            let matches = match marker {
                CommentMarker::Start => {
                    matches!(node, ImportedInlineNode::Opaque(name) if name == "w:commentRangeStart")
                }
                CommentMarker::End => {
                    matches!(node, ImportedInlineNode::Opaque(name) if name == "w:commentRangeEnd")
                }
                CommentMarker::Reference => opaque_run(node, "w:commentReference"),
            };
            if !matches
                || checked.is_some()
                || fields
                    .peek()
                    .is_some_and(|field| field.inline_index == index)
            {
                return Err(format!("inline {index}: {COMMENT_MISMATCH}"));
            }
            continue;
        }
        if let Some((bookmarks, paragraph)) = policy
            .bookmarks
            .as_mut()
            .filter(|(b, p)| b.expects_marker(*p, index))
        {
            let ImportedInlineNode::Opaque(name) = node else {
                return Err(format!("inline {index}: {BOOKMARK_MISMATCH}"));
            };
            if checked.is_some()
                || fields
                    .peek()
                    .is_some_and(|field| field.inline_index == index)
            {
                return Err(format!("inline {index}: {BOOKMARK_MISMATCH}"));
            }
            bookmarks
                .marker(*paragraph, index, name, end)
                .map_err(|error| format!("inline {index}: {error}"))?;
            continue;
        }
        if let Some(field) = fields.next_if(|field| field.inline_index == index) {
            let mismatch = || format!("inline {index}: {FIELD_MISMATCH}");
            if checked.is_some() {
                return Err(mismatch());
            }
            let direct_runs = match field.kind {
                StoredInlineKind::ComplexField { run_count } => {
                    if field.complex_runs.len() != run_count {
                        return Err(mismatch());
                    }
                    let mut stored = String::new();
                    let mut scalars = 0u32;
                    let mut typed_colors = Vec::new();
                    for (i, role) in field.complex_runs.iter().enumerate() {
                        let entry = if i == 0 {
                            node
                        } else {
                            inlines.next().ok_or_else(mismatch)?.1
                        };
                        match role {
                            StoredRunKind::Marker if opaque_run(entry, "w:fldChar") => {}
                            StoredRunKind::Instruction if opaque_run(entry, "w:instrText") => {}
                            StoredRunKind::Text => {
                                let ImportedInlineNode::Run(run) = entry else {
                                    return Err(mismatch());
                                };
                                let start = scalars;
                                for item in &run.items {
                                    let ImportedInline::Text(text) = item else {
                                        return Err(mismatch());
                                    };
                                    scalars = u32::try_from(text.chars().count())
                                        .ok()
                                        .and_then(|n| scalars.checked_add(n))
                                        .ok_or_else(mismatch)?;
                                    stored.push_str(text);
                                }
                                if let Some(Color::Rgb(rgb)) = run.format.color
                                    && start < scalars
                                {
                                    typed_colors.push(StoredColor {
                                        start,
                                        end: scalars,
                                        rgb,
                                    });
                                }
                            }
                            _ => {
                                return Err(mismatch());
                            }
                        }
                    }
                    if stored != field.text || typed_colors != field.colors {
                        return Err(mismatch());
                    }
                    run_count
                }
                kind => {
                    let tag = if kind == StoredInlineKind::Control {
                        "w:sdt"
                    } else {
                        "w:fldSimple"
                    };
                    if !matches!(node, ImportedInlineNode::Opaque(name) if name == tag) {
                        return Err(mismatch());
                    }
                    0
                }
            };
            project_run(
                TextRun::Stored {
                    text: &field.text,
                    direct_runs,
                    kind: field.kind,
                    colors: &field.colors,
                },
                false,
                &mut end,
            )?;
            continue;
        }
        match (node, checked) {
            (ImportedInlineNode::Run(run), None) => {
                project_run(TextRun::Ordinary(run), false, &mut end)?
            }
            (ImportedInlineNode::Revision(revision), None)
                if allow_revisions && matches!(revision.kind, "insertion" | "deletion") =>
            {
                for child in &revision.children {
                    let ImportedInlineNode::Run(run) = child else {
                        return Err(format!(
                            "inline {index}: expected a text-only tracked revision"
                        ));
                    };
                    if revision.kind == "insertion" {
                        project_run(TextRun::Ordinary(run), false, &mut end)?;
                    }
                }
            }
            (ImportedInlineNode::Hyperlink(link), Some(raw)) => {
                let target_matches = match &raw.target {
                    ResolvedHyperlinkTarget::External {
                        relationship_id, ..
                    } => {
                        link.relationship_id.as_ref() == Some(relationship_id)
                            && link.bookmark.is_none()
                    }
                    ResolvedHyperlinkTarget::Bookmark(name) => {
                        link.relationship_id.is_none() && link.bookmark.as_ref() == Some(name)
                    }
                };
                if !target_matches || link.tooltip.is_some() || link.children.len() != raw.run_count
                {
                    return Err(format!("inline {index}: {LINK_MISMATCH}"));
                }
                let start = end;
                for child in &link.children {
                    let ImportedInlineNode::Run(run) = child else {
                        return Err(format!("inline {index}: {LINK_MISMATCH}"));
                    };
                    project_run(TextRun::Ordinary(run), true, &mut end)?;
                }
                if start == end {
                    return Err(format!("inline {index}: hyperlink requires nonempty text"));
                }
                let links = links.as_mut().ok_or(LINK_MISMATCH)?;
                match &raw.target {
                    ResolvedHyperlinkTarget::External { url, .. } => {
                        links.external.push(LinkSpan {
                            start,
                            end,
                            target: url.clone(),
                        })
                    }
                    ResolvedHyperlinkTarget::Bookmark(name) => {
                        links.bookmarks.push(BookmarkLinkSpan {
                            paragraph: links.paragraph,
                            start,
                            end,
                            name: name.clone(),
                        })
                    }
                }
            }
            (_, Some(_)) => return Err(format!("inline {index}: {LINK_MISMATCH}")),
            (node, None) => {
                let kind = match node {
                    ImportedInlineNode::Hyperlink(_) => "hyperlink",
                    ImportedInlineNode::Revision(_) => "revision",
                    ImportedInlineNode::Fraction { .. } => "fraction",
                    ImportedInlineNode::Opaque(name) => name,
                    _ => "inline node",
                };
                return Err(format!("inline {index}: unsupported {kind}"));
            }
        }
    }
    if guarded.next().is_some() {
        return Err(LINK_MISMATCH.into());
    }
    if fields.next().is_some() {
        return Err(FIELD_MISMATCH.into());
    }
    if metrics.is_some_and(|m| m.run_sizes.len() != run_count) {
        return Err(SIZE_MISMATCH.into());
    }
    if policy
        .run_fonts
        .is_some_and(|fonts| fonts.len() != run_count)
    {
        return Err(FONT_MISMATCH.into());
    }
    let size = metrics.map(|metrics| {
        if spans.len() == 1 && spans[0].size == metrics.default_size {
            spans.clear();
        }
        ParagraphSize {
            default: metrics.default_size,
            spans,
            language: metrics.language,
        }
    });
    Ok((text, size))
}

fn opaque_run(node: &ImportedInlineNode, tag: &str) -> bool {
    matches!(node, ImportedInlineNode::Run(run)
        if matches!(run.items.as_slice(), [ImportedInline::Opaque(name)] if name == tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rocx::editor::{EditBatch, InlineAction, InlineEdit, LayoutEdit};
    use rocx::{HyperlinkProperties, HyperlinkTarget, ResolvedHyperlink, ResolvedInline};

    #[test]
    fn page_spec_only_ignores_nonzero_character_spacing_with_an_explicitly_disabled_grid() {
        use LayoutField::{GridCharSpace, GridMode};
        use LayoutValue::{Integer, Token};

        let doc =
            ImportedDocument::open(include_bytes!("../tests/fixtures/physical-font-sizes.docx"))
                .unwrap();
        let mut section = doc.sections().unwrap().remove(0);
        section.layout.remove(&GridMode);
        section.layout.remove(&GridCharSpace);
        let baseline = page_spec(&section, 0, true).unwrap();

        section.layout.insert(GridCharSpace, Integer(0));
        assert_eq!(page_spec(&section, 0, true).unwrap(), baseline);
        section.layout.insert(GridCharSpace, Integer(32768));
        assert_eq!(
            page_spec(&section, 0, true),
            Err("section 0: unsupported gridCharSpace".into())
        );

        section.layout.insert(GridMode, Token("default".into()));
        for spacing in [32768, -40] {
            section.layout.insert(GridCharSpace, Integer(spacing));
            assert_eq!(page_spec(&section, 0, true).unwrap(), baseline);
        }
        section.layout.insert(GridCharSpace, Token("32768".into()));
        assert_eq!(
            page_spec(&section, 0, true),
            Err("section 0: unsupported gridCharSpace".into())
        );

        for mode in ["lines", "linesAndChars", "snapToChars"] {
            section.layout.insert(GridMode, Token(mode.into()));
            for spacing in [0, 32768] {
                section.layout.insert(GridCharSpace, Integer(spacing));
                assert_eq!(
                    page_spec(&section, 0, true),
                    Err("section 0: unsupported gridMode".into())
                );
            }
        }
    }

    #[test]
    fn explicit_decimal_page_numbering_leaves_sectioned_projection_unchanged() {
        use LayoutField::PageFormat;
        use LayoutValue::Token;

        let doc =
            ImportedDocument::open(include_bytes!("../tests/fixtures/physical-font-sizes.docx"))
                .unwrap();
        let baseline = sectioned_flow(&doc, 640, &[]).unwrap();
        let section = doc.sections().unwrap().remove(0);
        let decimal = Token("decimal".into());
        let bytes = doc
            .preview_layout(&[LayoutEdit::Section(
                section.anchor,
                PageFormat,
                Some(decimal.clone()),
            )])
            .unwrap()
            .to_docx()
            .unwrap();
        let doc = ImportedDocument::open(&bytes).unwrap();
        assert_eq!(
            doc.sections().unwrap()[0].layout.get(&PageFormat),
            Some(&decimal)
        );
        let flow = sectioned_flow(&doc, 640, &[]).unwrap();
        assert_eq!(flow.page, baseline.page);
        assert_eq!(flow.text, baseline.text);
        assert_eq!(flow.styles, baseline.styles);
        assert_eq!(flow.sizes, baseline.sizes);
        let expected = Some("section 0: unsupported pageFormat");
        assert_eq!(plain_section(&doc).err().as_deref(), expected);
        assert_eq!(section_flow(&doc).err().as_deref(), expected);
        assert_eq!(section_sized_flow(&doc, 640).err().as_deref(), expected);
    }

    #[test]
    fn typed_page_spec_rejects_other_formats_and_all_explicit_starts() {
        use LayoutField::{PageFormat, PageStart};
        use LayoutValue::{Integer, Token};

        let doc =
            ImportedDocument::open(include_bytes!("../tests/fixtures/physical-font-sizes.docx"))
                .unwrap();
        let mut section = doc.sections().unwrap().remove(0);
        for format in [
            Token("lowerRoman".into()),
            Token("decimalZero".into()),
            Token("Decimal".into()),
            Integer(1),
        ] {
            section.layout.insert(PageFormat, format);
            assert_eq!(
                page_spec(&section, 0, true),
                Err("section 0: unsupported pageFormat".into())
            );
        }
        section.layout.insert(PageFormat, Token("decimal".into()));
        for start in [0, 1, 2] {
            section.layout.insert(PageStart, Integer(start));
            assert_eq!(
                page_spec(&section, 0, true),
                Err("section 0: unsupported pageStart".into())
            );
        }
    }

    #[test]
    fn sectioned_body_colors_coalesce_in_scalar_space_without_changing_text() {
        let doc =
            ImportedDocument::open(include_bytes!("../tests/fixtures/physical-font-sizes.docx"))
                .unwrap();
        assert!(section_sized_flow(&doc, 640).unwrap().colors.is_empty());
        let BodyBlock::Paragraph(paragraph) = &doc.body()[0] else {
            panic!("expected a paragraph");
        };
        let rgb = [0x12, 0xAB, 0x34];
        let replacement = |anchor, text: &str| InlineEdit {
            target: anchor,
            action: InlineAction::Replace(ResolvedInline::Text {
                text: text.into(),
                format: RunFormat {
                    color: Some(Color::Rgb(rgb)),
                    ..Default::default()
                },
                comment: None,
                revision: None,
            }),
        };
        let [
            _,
            ImportedInlineNode::Run(first),
            ImportedInlineNode::Run(second),
        ] = paragraph.inline_structure.as_slice()
        else {
            panic!("expected an uncolored prefix followed by two runs");
        };
        let edited = doc
            .preview_edits(EditBatch {
                inline_edits: &[
                    replacement(first.anchor.clone(), "😀e"),
                    replacement(second.anchor.clone(), "\u{301}"),
                ],
                ..Default::default()
            })
            .unwrap()
            .to_docx()
            .unwrap();
        let doc = ImportedDocument::open(&edited).unwrap();
        let flow = sectioned_flow(&doc, 640, &[]).unwrap();
        assert_eq!(flow.text[0], "small 😀e\u{301}");
        assert_eq!(flow.colors.len(), flow.text.len());
        let [span] = flow.colors[0].as_slice() else {
            panic!("expected equal RGB to coalesce across the combining-mark boundary");
        };
        assert_eq!((span.start, span.end, span.rgb), (6, 9, rgb));
        assert!(flow.colors[1..].iter().all(Vec::is_empty));
        let error = section_sized_flow(&doc, 640).err().unwrap();
        assert!(error.contains("unsupported w:color"), "{error}");
    }

    #[test]
    fn links_share_the_scalar_stream_with_sizes_and_colors_but_keep_distinct_boundaries() {
        let doc =
            ImportedDocument::open(include_bytes!("../tests/fixtures/physical-font-sizes.docx"))
                .unwrap();
        let legacy = section_sized_flow(&doc, 640).unwrap();
        assert_eq!(legacy.links.len(), legacy.text.len());
        assert!(legacy.links.iter().all(Vec::is_empty));
        let BodyBlock::Paragraph(paragraph) = &doc.body()[0] else {
            panic!("expected a paragraph");
        };
        let [
            _,
            ImportedInlineNode::Run(first),
            ImportedInlineNode::Run(second),
        ] = paragraph.inline_structure.as_slice()
        else {
            panic!("expected prefix and two replaceable runs");
        };
        let url = "HTTPS://example.test/guide?q=a&x=%20#top";
        let target = HyperlinkTarget::external(url).unwrap();
        let rgb = [0x12, 0xAB, 0x34];
        let text = |text: &str, size| ResolvedInline::Text {
            text: text.into(),
            format: RunFormat {
                size,
                color: Some(Color::Rgb(rgb)),
                ..RunFormat::default()
            },
            comment: None,
            revision: None,
        };
        let link = |anchor, children| InlineEdit {
            target: anchor,
            action: InlineAction::Replace(ResolvedInline::Hyperlink(
                ResolvedHyperlink::new(
                    target.clone(),
                    children,
                    HyperlinkProperties::default().with_history(true),
                )
                .unwrap(),
            )),
        };
        let bytes = doc
            .preview_edits(EditBatch {
                inline_edits: &[
                    link(
                        first.anchor.clone(),
                        vec![text("é", Some(15.0)), text("x", Some(10.0))],
                    ),
                    link(second.anchor.clone(), vec![text("word", Some(10.0))]),
                ],
                ..Default::default()
            })
            .unwrap()
            .to_docx()
            .unwrap();
        let doc = ImportedDocument::open(&bytes).unwrap();
        let flow = sectioned_flow(&doc, 640, &[]).unwrap();
        assert_eq!(flow.text[0], "small éxword");
        assert_eq!(flow.links.len(), flow.text.len());
        let [first, second] = flow.links[0].as_slice() else {
            panic!("adjacent links must stay distinct");
        };
        assert_eq!((first.start, first.end, first.target.as_ref()), (6, 8, url));
        assert_eq!(
            (second.start, second.end, second.target.as_ref()),
            (8, 12, url)
        );
        assert!(flow.links[1..].iter().all(Vec::is_empty));
        let [color] = flow.colors[0].as_slice() else {
            panic!("equal RGB should coalesce despite link boundaries");
        };
        assert_eq!((color.start, color.end, color.rgb), (6, 12, rgb));
        let spans = &flow.sizes[0].spans;
        assert_eq!((spans[1].end, spans[1].size), (7, 960));
        assert_eq!((spans[2].end, spans[2].size), (12, 640));
        assert!(
            section_sized_flow(&doc, 640)
                .err()
                .unwrap()
                .contains("unsupported w:hyperlink")
        );

        let BodyBlock::Paragraph(paragraph) = &doc.body()[0] else {
            panic!("expected a paragraph");
        };
        let mut raw = resolve_sectioned_table_flow(&doc, 640).unwrap();
        raw.hyperlinks[0][0].run_count += 1;
        let err = project_body_runs(
            &paragraph.inline_structure,
            Some(&raw.paragraphs[0]),
            None,
            None,
            Some(ParagraphLinks {
                paragraph: 0,
                guarded: &raw.hyperlinks[0],
                external: &mut Vec::new(),
                bookmarks: &mut Vec::new(),
            }),
            &[],
            RunPolicy::default(),
        )
        .err()
        .unwrap();
        assert!(err.contains("hyperlink projections differ"), "{err}");
    }

    #[test]
    fn sectioned_png_reserves_the_original_slot_without_text_or_inherited_size() {
        let doc =
            ImportedDocument::open(include_bytes!("../tests/fixtures/physical-inline-png.docx"))
                .unwrap();
        let flow = sectioned_flow(&doc, 640, &[]).unwrap();
        assert_eq!(flow.text, ["Before", "", "After"]);
        assert_eq!(flow.sections[0].end, 3);
        let [image] = flow.images.as_slice() else {
            panic!("expected one image");
        };
        assert_eq!(
            (image.body_index, image.width, image.height),
            (1, 2560, 2176)
        );
        let DrawingPaint::Picture {
            part_name, bytes, ..
        } = &image.paint
        else {
            panic!("expected picture media");
        };
        assert_eq!(part_name.as_ref(), "word/media/image1.png");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(flow.draft_sizes, [768, 640, 768]);
        assert_eq!(flow.sizes[1].default, 640);
        assert!(flow.sizes[1].spans.is_empty());
        assert_eq!(flow.styles[1], FlowStyle::default());
        assert!(flow.links[1].is_empty() && flow.colors[1].is_empty());
        assert!(plain_section(&doc).is_err());
        assert!(section_flow(&doc).is_err());
        assert!(section_sized_flow(&doc, 640).is_err());
    }

    #[test]
    fn sectioned_table_preserves_body_slots_and_uses_typed_cell_text() {
        let doc = ImportedDocument::open(include_bytes!(
            "../tests/fixtures/physical-fixed-grid-table.docx"
        ))
        .unwrap();
        for error in [
            plain_section(&doc).err().unwrap(),
            section_flow(&doc).err().unwrap(),
            section_sized_flow(&doc, 640).err().unwrap(),
        ] {
            assert!(
                error.contains("body block 1:") && error.contains("unsupported"),
                "{error}"
            );
        }
        let flow = sectioned_flow(&doc, 640, &[]).unwrap();
        assert_eq!(flow.text, ["Before", "", "After"]);
        assert_eq!(flow.colors.len(), 3);
        assert!(flow.colors.iter().all(Vec::is_empty));
        assert_eq!(flow.links.len(), 3);
        assert!(flow.links.iter().all(Vec::is_empty));
        assert_eq!(flow.styles.len(), 3);
        assert_eq!(flow.draft_sizes, [768, 640, 768]);
        assert_eq!(
            flow.sizes.iter().map(|p| p.default).collect::<Vec<_>>(),
            [768, 640, 768]
        );
        assert_eq!(flow.sections[0].end, 3);
        let [table] = flow.tables.as_slice() else {
            panic!("expected one table");
        };
        assert_eq!(table.body_index, 1);
        assert_eq!(table.width, 5120);
        assert_eq!(
            table.row_split,
            [crate::table_layout::TableRowSplit::Keep; 2]
        );
        assert_eq!(table.rows[0][0].width, 2560);
        assert_eq!(table.margins, [128; 4]);
        assert_eq!(table.rows[0][0].text, "Alpha Delta");
        assert_eq!(table.rows[0][0].size.default, 768);
        assert!(table.rows.iter().flatten().all(|cell| cell.row_span == 1));
        assert_eq!(table.rows[1][1].text, "End");
    }

    #[test]
    fn sectioned_table_projects_vertical_merge_and_keeps_the_physical_continuation() {
        let doc = ImportedDocument::open(include_bytes!(
            "../tests/fixtures/physical-vertical-table-merge.docx"
        ))
        .unwrap();
        let flow = sectioned_flow(&doc, 640, &[]).unwrap();
        assert_eq!(flow.text, ["Before", "", "After"]);
        let table = &flow.tables[0];
        let rows = table
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| (cell.text.as_str(), cell.row_span, cell.width))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [
                vec![("Delta Delta Alpha", 2, 2560), ("Right", 1, 2560)],
                vec![("", 0, 2560), ("End", 1, 2560)]
            ]
        );
    }

    #[test]
    fn fixed_grid_converts_cumulative_edges_without_drifting() {
        assert_eq!(grid_widths(&[801, 801, 801]).unwrap(), [2563, 2563, 2564]);
        assert!(grid_widths(&[u32::MAX]).is_err());
    }
}
