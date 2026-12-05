//! Workspace-only checks for direct markup hidden by the typed layout views.

use std::collections::BTreeSet;

use super::{
    ImportedDocument, LayoutField, LayoutValue, layout, missing_body, resource_fields::Part,
};
use crate::{
    Diagnostic, Result, Rule,
    ooxml::WordParts,
    xml::{Content, Node},
};

type Check = std::result::Result<(), String>;

use font_sizes::SizeResolver;

mod bookmarks;
mod direct_faces;
mod final_revisions;
mod font_sizes;
mod footnotes;
mod hyperlinks;
mod inline_controls;
mod inline_images;
mod inline_page_breaks;
mod locked_weight_control;
mod numbering;
mod page_borders;
mod sectioned;
mod spacing;
mod stored_fields;
mod stories;
mod tables;
mod theme;
mod weighted_table;

pub use bookmarks::ResolvedBodyBookmark;
pub use comments::{ResolvedCommentRange, ResolvedCommentRun};

mod comments;
mod math_fractions;
pub use direct_faces::{
    ResolvedDirectFontParagraph, resolve_direct_font_faces, resolve_sectioned_direct_font_faces,
    resolve_sectioned_direct_font_flow,
};
pub use footnotes::ResolvedFootnote;
pub use hyperlinks::{ResolvedBodyHyperlink, ResolvedHyperlinkTarget};
pub use inline_images::{
    ImageFormat, ResolvedBodyChart, ResolvedBodyImage, ResolvedLabeledShape, ResolvedTextBox,
    ShapeOutlinePaint,
};
pub use locked_weight_control::{
    LOCKED_CONTROL_FAMILY, ResolvedFormatWeightFlow, ResolvedLockedWeightFlow,
    resolve_format_weight_flow, resolve_locked_weight_control_flow,
};
pub use math_fractions::ResolvedBodyFraction;
pub use numbering::{
    DirectListSpec, ListLabelFace, ListLabelFormat, ListLabelTemplate, ListRestart,
    direct_list_specs,
};
pub use spacing::{ResolvedLineSpacing, ResolvedParagraphSpacing};
pub use stored_fields::{ResolvedStoredInline, StoredColor, StoredInlineKind, StoredRunKind};
pub use stories::{
    ResolvedStoryParagraph, StoryAlignment, resolve_pinned_header_paragraphs,
    resolve_primary_face_story_paragraphs, resolve_story_font_sizes, resolve_story_paragraphs,
};
pub use tables::{
    FixedGridTable, ResolvedFixedGridTable, ResolvedSectionedFlow, TableMarginsTwips,
    TableRowSplit, fixed_grid_tables, resolve_sectioned_table_flow,
};
pub use weighted_table::{
    ResolvedWeightedCell, ResolvedWeightedTableFlow, resolve_weighted_table_flow,
};

const IGNORABLE: &str = "{http://schemas.openxmlformats.org/markup-compatibility/2006}Ignorable";

#[derive(Clone, Copy)]
enum Profile {
    Plain,
    Direct,
    FontSizes,
    DirectFontFaces,
    SectionedFontSizes,
    SectionedDirectFontFaces,
    SectionedTableFlow,
    StoryFontSizes,
    StoryPaint,
    StoryPrimaryFace,
    CellFontSizes,
    NumberedCellFontSizes,
    LockedWeightControl,
    FormatWeight,
    WeightedTable,
}

impl Profile {
    fn allows_direct(self) -> bool {
        matches!(self, Self::Direct | Self::FontSizes | Self::DirectFontFaces)
            || self.allows_sections()
    }

    fn allows_sizes(self) -> bool {
        matches!(
            self,
            Self::FontSizes
                | Self::DirectFontFaces
                | Self::SectionedFontSizes
                | Self::SectionedDirectFontFaces
                | Self::SectionedTableFlow
                | Self::StoryFontSizes
                | Self::StoryPaint
                | Self::StoryPrimaryFace
                | Self::CellFontSizes
                | Self::NumberedCellFontSizes
        )
    }

    fn allows_sections(self) -> bool {
        matches!(
            self,
            Self::SectionedFontSizes | Self::SectionedDirectFontFaces | Self::SectionedTableFlow
        )
    }

    fn allows_faces(self) -> bool {
        matches!(
            self,
            Self::DirectFontFaces | Self::SectionedDirectFontFaces | Self::StoryPrimaryFace
        )
    }

    fn allows_numbering(self) -> bool {
        matches!(self, Self::SectionedFontSizes | Self::SectionedTableFlow)
    }

    fn allows_story_variants(self) -> bool {
        matches!(
            self,
            Self::SectionedTableFlow | Self::SectionedDirectFontFaces | Self::WeightedTable
        )
    }

    fn is_story(self) -> bool {
        matches!(
            self,
            Self::StoryFontSizes | Self::StoryPaint | Self::StoryPrimaryFace
        )
    }
}

/// Active inherited Latin language in the guarded named-face profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LatinLanguage {
    EnUs,
}

/// Effective sizes of eligible runs in paragraph order, in 1/64 point,
/// and the paragraph-wide shaping language when explicitly resolved.
#[derive(Debug, PartialEq, Eq)]
pub struct ResolvedParagraphSizes {
    pub default_size: i32,
    pub run_sizes: Vec<i32>,
    pub language: Option<LatinLanguage>,
}

/// Check direct layout markup and resolve the guarded Latin font-size cascade.
pub fn resolve_font_sizes(
    doc: &ImportedDocument,
    baseline: i32,
) -> Result<Vec<ResolvedParagraphSizes>> {
    resolve_profile_sizes(doc, baseline, Profile::FontSizes)
}

/// As in [`resolve_font_sizes`], but accept direct paragraph section boundaries
/// and verify direct default header/footer relationships.
///
/// Caller must check typed section ranges, transitions, geometry, and story
/// content (see [`resolve_story_font_sizes`]), and resolve supported
/// direct numbering with [`direct_list_specs`].
/// Reject active mirrored margins, top gutter, book-fold printing, and
/// two-pages-per-sheet printing in the relationship-selected settings part,
/// as well as different first-page or even-page story selection.
/// Automatic hyphenation must be off or explicitly suppressed in document
/// paragraph defaults; the engine does not insert dictionary hyphens.
/// Other settings (such as layout compatibility and printer
/// metrics), alternate style catalogs, and other parts are not inspected.
pub fn resolve_sectioned_font_sizes(
    doc: &ImportedDocument,
    baseline: i32,
) -> Result<Vec<ResolvedParagraphSizes>> {
    resolve_profile_sizes(doc, baseline, Profile::SectionedFontSizes)
}

fn resolve_profile_sizes(
    doc: &ImportedDocument,
    baseline: i32,
    profile: Profile,
) -> Result<Vec<ResolvedParagraphSizes>> {
    let root = doc.package.word(&doc.main)?;
    let body = verify_document_profile(&root, profile)?;
    if profile.allows_sections() {
        sectioned::verify_settings(doc, profile, false, false, false)?;
        stories::verify_references(doc, body)?;
    }
    let styles = doc.style_part()?;
    size_resolver(
        doc,
        styles.as_ref().map(|(_, root)| root),
        baseline,
        profile,
    )?
    .body(body)
}

fn resolve_sizes(
    doc: &ImportedDocument,
    container: &Node,
    baseline: i32,
    include_links: bool,
) -> Result<Vec<ResolvedParagraphSizes>> {
    let styles = doc.style_part()?;
    SizeResolver::new(
        styles.as_ref().map(|(_, root)| root),
        baseline,
        Profile::StoryFontSizes,
    )?
    .body_with_links(container, include_links)
}

fn size_resolver<'a>(
    doc: &ImportedDocument,
    styles: Option<&'a Node>,
    baseline: i32,
    profile: Profile,
) -> Result<SizeResolver<'a>> {
    let resolver = SizeResolver::new(styles, baseline, profile)?;
    if (profile.allows_sections()
        || matches!(
            profile,
            Profile::LockedWeightControl | Profile::FormatWeight
        ))
        && let Some((path, settings)) = Part::Settings.load(&doc.package, &doc.main)?
    {
        let check = || -> Check {
            let mut switches = settings
                .elements()
                .filter(|node| node.name == "w:autoHyphenation");
            let Some(switch) = switches.next() else {
                return Ok(());
            };
            if switches.next().is_some() {
                return Err("duplicate w:autoHyphenation in w:settings".into());
            }
            // The sectioned paragraph and active style guards do not allow
            // overriding suppression. Never accept unsuppressed dictionary
            // hyphenation as if this engine laid it out.
            if sectioned::on_off_switch(switch, "setting")? && !resolver.suppresses_auto_hyphens {
                return Err("unsupported active setting w:autoHyphenation without explicit document-default w:suppressAutoHyphens".into());
            }
            Ok(())
        };
        check().map_err(|message| Diagnostic::new(Rule::UnsupportedProfile, message).at(path))?;
    }
    Ok(resolver)
}

/// Check the main story's direct markup after the consumer's typed checks.
///
/// This does not resolve styles, document settings, or other package parts.
pub fn verify_plain_flow(doc: &ImportedDocument) -> Result<()> {
    verify_flow(doc, false)
}

/// As in [`verify_plain_flow`], additionally allowing direct before/after
/// spacing and direct twip indents. The consumer checks the resulting geometry.
pub fn verify_direct_flow(doc: &ImportedDocument) -> Result<()> {
    verify_flow(doc, true)
}

/// Read an editable working-text paragraph from its original snapshot.
/// This applies the native scalar edit checks and excludes split runs.
pub fn working_text(doc: &ImportedDocument, target: &super::ParagraphAnchor) -> Result<String> {
    doc.validate_snapshot(&target.snapshot)?;
    let root = doc.package.word(&doc.main)?;
    let body = root.child("w:body").ok_or_else(missing_body)?;
    super::ranges::working_text(body, target.body_index)
}

/// Check the same single-line XML constraints as native text edit payloads.
pub fn validate_working_text(text: &str) -> Result<()> {
    super::text::validate_text(text)
}

fn verify_flow(doc: &ImportedDocument, allow_direct: bool) -> Result<()> {
    let root = doc.package.word(&doc.main)?;
    verify_document(&root, allow_direct)
}

fn verify_document(root: &Node, allow_direct: bool) -> Result<()> {
    let profile = if allow_direct {
        Profile::Direct
    } else {
        Profile::Plain
    };
    verify_document_profile(root, profile).map(|_| ())
}

fn verify_document_profile(root: &Node, profile: Profile) -> Result<&Node> {
    verify_document_markup(root, profile, None, None)
}

fn verify_document_markup<'a>(
    root: &'a Node,
    profile: Profile,
    mut tables: Option<&mut Vec<tables::GuardedTable<'a>>>,
    mut images: Option<&mut Vec<inline_images::GuardedDrawing<'a>>>,
) -> Result<&'a Node> {
    let error_at =
        |location: &str, message| Diagnostic::new(Rule::UnsupportedProfile, message).at(location);
    // Ignorable only names namespaces: their markup is still checked below.
    attrs(root, &[IGNORABLE]).map_err(|e| error_at("main document", e))?;
    content(root, Children::Elements).map_err(|e| error_at("main document", e))?;
    let mut children = root.elements();
    let body = children.next().ok_or_else(missing_body)?;
    if body.name != "w:body" || children.next().is_some() {
        return Err(error_at("main document", "expected one direct body".into()).into());
    }
    attrs(body, &[]).map_err(|e| error_at("body", e))?;
    content(body, Children::Elements).map_err(|e| error_at("body", e))?;
    let mut section_seen = false;
    let terminal_location = if profile.allows_sections() {
        "terminal section"
    } else {
        "section 0"
    };
    for (index, block) in body.elements().enumerate() {
        if section_seen {
            return Err(error_at(
                terminal_location,
                "section properties must be unique and terminal".into(),
            )
            .into());
        }
        match block.name.as_str() {
            "w:sectPr" => {
                section_seen = true;
                section(block, profile).map_err(|e| error_at(terminal_location, e))?;
            }
            "w:p" if images.is_some() && inline_images::has_direct_drawing(block) => {
                images.as_deref_mut().unwrap().push(
                    inline_images::verify_shape(block, index)
                        .map_err(|e| error_at(&format!("body block {index}"), e))?,
                );
            }
            "w:p"
                if matches!(profile, Profile::SectionedTableFlow)
                    && math_fractions::has_direct_math(block) =>
            {
                math_fractions::operands(block)
                    .map_err(|e| error_at(&format!("body block {index}"), e))?;
            }
            "w:p" => paragraph(block, profile)
                .map_err(|e| error_at(&format!("body block {index}"), e))?,
            "w:tbl" if tables.is_some() => {
                let tables = tables.as_deref_mut().unwrap();
                tables.push(
                    if matches!(profile, Profile::WeightedTable) {
                        tables::discover_weighted_table(block, index)
                    } else {
                        tables::discover_table(block, index, false)
                    }
                    .map_err(|e| error_at(&format!("body block {index}"), e))?,
                );
            }
            _ => {
                return Err(error_at(
                    &format!("body block {index}"),
                    format!("unsupported {}", block.name),
                )
                .into());
            }
        }
    }
    Ok(body)
}

fn attrs(node: &Node, allowed: &[&str]) -> Check {
    for (name, _) in &node.attrs {
        if name.declaration().is_none() && !allowed.contains(&name.as_str()) {
            return Err(format!("unsupported {} attribute {name}", node.name));
        }
    }
    Ok(())
}

enum Children {
    Elements,
    Text,
    Empty,
}

fn content(node: &Node, children: Children) -> Check {
    let valid = node.children.iter().all(|child| match child {
        Content::Element(_) => matches!(children, Children::Elements),
        Content::Text(s) => {
            matches!(children, Children::Text)
                || s.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
        }
        // An XML comment cannot alter the flow. Do not treat arbitrary raw
        // content or processing instructions as comments.
        Content::Raw(raw) => raw.starts_with("<!--"),
    });
    if valid {
        Ok(())
    } else {
        Err(format!("unsupported content in {}", node.name))
    }
}

fn shape(node: &Node, name: &str, allowed: &[&str], children: Children) -> Check {
    if node.name != name {
        return Err(format!("expected {name}, found {}", node.name));
    }
    attrs(node, allowed)?;
    content(node, children)
}

fn leaf(node: &Node, name: &str, allowed: &[&str]) -> Check {
    shape(node, name, allowed, Children::Empty)
}

fn exact<const N: usize>(node: &Node) -> std::result::Result<[&Node; N], String> {
    let mut children = node.elements();
    let mut items = [node; N];
    let error = || format!("expected exactly {N} children in {}", node.name);
    for item in &mut items {
        *item = children.next().ok_or_else(error)?;
    }
    if children.next().is_some() {
        return Err(error());
    }
    Ok(items)
}

fn unique_properties(props: &Node) -> Check {
    let mut names = BTreeSet::new();
    for item in props.elements() {
        if !names.insert(item.name.as_str()) {
            return Err(format!("duplicate {} in {}", item.name, props.name));
        }
    }
    Ok(())
}

// Revision-session IDs and Word's paragraph/text IDs identify source markup;
// they do not select formatting. Only these specific attributes are allowed.
const RUN_IDS: &[&str] = &["w:rsidR", "w:rsidRPr", "w:rsidDel"];
const SECTION_IDS: &[&str] = &["w:rsidR", "w:rsidRPr", "w:rsidDel", "w:rsidSect"];
const PARAGRAPH_IDS: &[&str] = &[
    "w:rsidR",
    "w:rsidRPr",
    "w:rsidDel",
    "w:rsidRDefault",
    "w:rsidP",
    "{http://schemas.microsoft.com/office/word/2010/wordml}paraId",
    "{http://schemas.microsoft.com/office/word/2010/wordml}textId",
];

fn paragraph(node: &Node, profile: Profile) -> Check {
    attrs(node, PARAGRAPH_IDS)?;
    content(node, Children::Elements)?;
    if matches!(
        profile,
        Profile::LockedWeightControl | Profile::FormatWeight
    ) {
        return locked_weight_control::verify_paragraph(node);
    }
    if matches!(profile, Profile::WeightedTable) {
        return weighted_table::verify_text_runs(node, false);
    }
    let mut children = node.elements().peekable();
    let mut justified = false;
    if children.peek().is_some_and(|p| p.name == "w:pPr") {
        let props = children.next().unwrap();
        justified = matches!(profile, Profile::SectionedTableFlow)
            && props.child("w:jc").and_then(|jc| jc.get("w:val")) == Some("both");
        if justified {
            for name in ["w:numPr", "w:tabs"] {
                if props.child(name).is_some() {
                    return Err(format!("unsupported {name} in justified paragraph"));
                }
            }
        }
        if profile.allows_numbering() && props.child("w:numPr").is_some() {
            numbering::direct_reference(node)?;
        }
        paragraph_properties(props, profile)?;
        if sectioned::has_decimal_tab(node) {
            sectioned::decimal_tab_runs(node.elements().skip(1))?;
        }
    }
    let mut children = children.enumerate();
    while let Some((index, child)) = children.next() {
        match child.name.as_str() {
            "w:pPr" => return Err("duplicate or misplaced w:pPr".into()),
            "w:r" if justified => {
                run_markup(child, profile, true).map_err(|e| format!("run {index}: {e}"))?;
            }
            _ if justified => {
                return Err(format!("unsupported {} in justified paragraph", child.name));
            }
            "w:r"
                if matches!(profile, Profile::SectionedTableFlow)
                    && stored_fields::starts_complex(child) =>
            {
                stored_fields::complex(child, children.by_ref().map(|(_, node)| node))
                    .map_err(|e| format!("inline {index}: {e}"))?;
            }
            "w:r"
                if matches!(profile, Profile::SectionedTableFlow)
                    && child.child("w:footnoteReference").is_some() =>
            {
                footnotes::reference(child).map_err(|e| format!("inline {index}: {e}"))?;
            }
            "w:r"
                if matches!(profile, Profile::SectionedTableFlow)
                    && child.child("w:commentReference").is_some() =>
            {
                comments::reference(child).map_err(|e| format!("inline {index}: {e}"))?;
            }
            "w:r" => run(child, profile).map_err(|e| format!("run {index}: {e}"))?,
            "w:hyperlink" if matches!(profile, Profile::SectionedTableFlow) => {
                hyperlinks::verify_shape(child).map_err(|e| format!("inline {index}: {e}"))?;
            }
            "w:hyperlink" if matches!(profile, Profile::StoryPaint) => {
                hyperlinks::verify_story_shape(child)
                    .map_err(|e| format!("inline {index}: {e}"))?;
            }
            "w:bookmarkStart" | "w:bookmarkEnd"
                if matches!(profile, Profile::SectionedTableFlow) =>
            {
                bookmarks::verify_shape(child).map_err(|e| format!("inline {index}: {e}"))?;
            }
            "w:commentRangeStart" | "w:commentRangeEnd"
                if matches!(profile, Profile::SectionedTableFlow) =>
            {
                comments::marker(child).map_err(|e| format!("inline {index}: {e}"))?;
            }
            "w:fldSimple" if matches!(profile, Profile::SectionedTableFlow) => {
                stored_fields::verify_shape(child).map_err(|e| format!("inline {index}: {e}"))?;
            }
            "w:fldSimple" if matches!(profile, Profile::StoryPaint) => {
                stored_fields::verify_story_field(child)
                    .map_err(|e| format!("inline {index}: {e}"))?;
            }
            "w:ins" | "w:del" if matches!(profile, Profile::SectionedTableFlow) => {
                final_revisions::verify_shape(child).map_err(|e| format!("inline {index}: {e}"))?;
            }
            "w:sdt" if matches!(profile, Profile::SectionedTableFlow) => {
                inline_controls::verify_shape(child).map_err(|e| format!("inline {index}: {e}"))?;
            }
            _ => return Err(format!("unsupported {}", child.name)),
        }
    }
    Ok(())
}

fn paragraph_properties(props: &Node, profile: Profile) -> Check {
    use LayoutField::*;
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    unique_properties(props)?;
    let values = layout::inspect(Some(props), false);
    let mut properties = props.elements().peekable();
    while let Some(prop) = properties.next() {
        if profile.is_story()
            || matches!(
                profile,
                Profile::CellFontSizes | Profile::NumberedCellFontSizes
            )
        {
            let kind = if profile.is_story() { "story" } else { "cell" };
            if matches!(
                profile,
                Profile::NumberedCellFontSizes | Profile::StoryPaint
            ) && prop.name == "w:numPr"
            {
                attrs(prop, &[])?;
                content(prop, Children::Elements)?;
                continue;
            }
            attrs(prop, &["w:val"])?;
            content(prop, Children::Empty)?;
            match prop.name.as_str() {
                "w:pStyle" => (),
                "w:jc" if profile.is_story() => {
                    stories::alignment(prop)?;
                }
                "w:jc" if prop.get("w:val") == Some("left") => (),
                "w:jc" => return Err(format!("only explicit left {kind} alignment is supported")),
                _ => {
                    return Err(format!(
                        "unsupported {kind} paragraph property {}",
                        prop.name
                    ));
                }
            }
            continue;
        }
        let field = match prop.name.as_str() {
            "w:jc" => Alignment,
            "w:keepNext" => KeepWithNext,
            "w:keepLines" => KeepTogether,
            "w:pageBreakBefore" => PageBreakBefore,
            "w:widowControl" => WidowControl,
            "w:suppressLineNumbers" => SuppressLineNumbers,
            "w:bidi" => ParagraphBidi,
            "w:snapToGrid" => SnapToGrid,
            "w:contextualSpacing" => ContextualSpacing,
            "w:mirrorIndents" => MirrorIndents,
            "w:spacing" if profile.allows_direct() => {
                attrs(prop, &["w:before", "w:after", "w:line", "w:lineRule"])?;
                content(prop, Children::Empty)?;
                for (attr, field) in [("w:before", SpaceBefore), ("w:after", SpaceAfter)] {
                    if prop.get(attr).is_some() && !values.contains_key(&field) {
                        return Err(format!("unreadable w:spacing attribute {attr}"));
                    }
                }
                match (prop.get("w:lineRule"), values.get(&LineHeight)) {
                    (None, None) if prop.get("w:line").is_none() => (),
                    (Some("atLeast"), Some(crate::editor::LayoutValue::Integer(_))) => (),
                    // For sectioned body flow the resolver additionally requires
                    // an inherited line pair to override.
                    (Some("auto"), height)
                        if matches!(
                            profile,
                            Profile::FontSizes
                                | Profile::SectionedTableFlow
                                | Profile::SectionedDirectFontFaces
                        ) =>
                    {
                        if !matches!(height, Some(crate::editor::LayoutValue::Integer(n)) if *n >= 240)
                        {
                            return Err(
                                "expected explicit auto line spacing of at least 240".into()
                            );
                        }
                    }
                    _ => return Err("expected explicit positive atLeast line spacing".into()),
                }
                continue;
            }
            "w:ind" if profile.allows_direct() => {
                indents(prop)?;
                continue;
            }
            "w:tabs" if matches!(profile, Profile::SectionedTableFlow) => {
                attrs(prop, &[])?;
                content(prop, Children::Elements)?;
                let Some(crate::editor::LayoutValue::Tabs(typed)) = values.get(&TabStops) else {
                    return Err("unreadable direct tab stops".into());
                };
                if typed.is_empty() || typed.len() > 32 || typed.len() != prop.elements().count() {
                    return Err("expected one to 32 direct tab stops".into());
                }
                let mut last = 0;
                for (raw, tab) in prop.elements().zip(typed) {
                    attrs(raw, &["w:pos", "w:val", "w:leader"])?;
                    content(raw, Children::Empty)?;
                    if raw.name != "w:tab"
                        || !matches!(
                            tab.alignment.as_str(),
                            "left" | "center" | "right" | "decimal"
                        )
                        || raw.get("w:pos").and_then(|value| value.parse::<i32>().ok())
                            != Some(tab.position)
                        || tab.position <= last
                        || !matches!(tab.leader.as_deref(), None | Some("none"))
                    {
                        return Err(
                            "expected increasing positive left, center, right, or decimal tab stops without leaders"
                                .into(),
                        );
                    }
                    last = tab.position;
                }
                if typed.len() != 1 && typed.iter().any(|tab| tab.alignment == "decimal") {
                    return Err("a decimal tab stop must be the only direct stop".into());
                }
                continue;
            }
            "w:pStyle" if profile.allows_sizes() => {
                attrs(prop, &["w:val"])?;
                content(prop, Children::Empty)?;
                continue;
            }
            // The native paragraph reader checks the reference values and
            // shape; it does not check the order of the two children.
            "w:numPr" if profile.allows_numbering() => {
                if prop
                    .elements()
                    .map(|child| child.name.as_str())
                    .eq(["w:ilvl", "w:numId"])
                {
                    continue;
                }
                return Err("w:numPr requires exactly w:ilvl followed by w:numId".into());
            }
            // An empty paragraph-mark formatting container is a no-op.
            "w:rPr" => {
                attrs(prop, &[])?;
                content(prop, Children::Empty)?;
                continue;
            }
            "w:sectPr" if profile.allows_sections() => {
                if properties.peek().is_some() {
                    return Err("w:sectPr must be the last property in w:pPr".into());
                }
                section(prop, profile)?;
                continue;
            }
            _ => return Err(format!("unsupported paragraph property {}", prop.name)),
        };
        attrs(prop, &["w:val"])?;
        content(prop, Children::Empty)?;
        if matches!(field, Alignment)
            && prop.get("w:val") == Some("both")
            && !matches!(profile, Profile::SectionedTableFlow)
        {
            return Err("w:jc=\"both\" requires sectioned body text".into());
        }
        if matches!(field, Alignment)
            && prop.get("w:val") == Some("start")
            && !(matches!(
                profile,
                Profile::SectionedTableFlow | Profile::SectionedDirectFontFaces
            ) && props.child("w:bidi").is_some_and(|bidi| {
                sectioned::on_off_switch(bidi, "paragraph property") == Ok(false)
            }))
        {
            return Err(
                "w:jc=\"start\" requires explicit left-to-right sectioned body text".into(),
            );
        }
        if !values.contains_key(&field) {
            return Err(format!("unreadable paragraph property {}", prop.name));
        }
    }
    Ok(())
}

fn indents(node: &Node) -> Check {
    attrs(node, &["w:left", "w:right", "w:firstLine", "w:hanging"])?;
    content(node, Children::Empty)?;
    if node.get("w:firstLine").is_some() && node.get("w:hanging").is_some() {
        return Err("w:ind cannot contain both w:firstLine and w:hanging".into());
    }
    // The typed view aliases both first-line attributes into a signed field
    // (and omits invalid hanging values). Check the original magnitudes here.
    let twips = |attr| {
        let Some(raw) = node.get(attr) else {
            return Ok(0);
        };
        let value = raw
            .parse::<i32>()
            .map_err(|_| format!("unreadable w:ind attribute {attr}"))?;
        if value < 0 {
            return Err(format!("negative w:ind attribute {attr}"));
        }
        Ok(value)
    };
    let left = twips("w:left")?;
    twips("w:right")?;
    twips("w:firstLine")?;
    if twips("w:hanging")? > left {
        return Err("paragraph hanging indent crosses the content's left edge".into());
    }
    Ok(())
}

fn run(node: &Node, profile: Profile) -> Check {
    run_markup(node, profile, false)
}

fn run_markup(node: &Node, profile: Profile, justified: bool) -> Check {
    attrs(node, RUN_IDS)?;
    content(node, Children::Elements)?;
    for (index, child) in node.elements().enumerate() {
        match child.name.as_str() {
            "w:rPr" if index == 0 => {
                attrs(child, &[])?;
                if profile.allows_sizes() {
                    content(child, Children::Elements)?;
                    unique_properties(child)?;
                    for prop in child.elements() {
                        match prop.name.as_str() {
                            "w:sz" => {
                                attrs(prop, &["w:val"])?;
                                content(prop, Children::Empty)?;
                            }
                            "w:rFonts" if profile.allows_faces() => {
                                direct_faces::declaration(prop)?;
                            }
                            "w:color"
                                if !justified
                                    && matches!(
                                        profile,
                                        Profile::SectionedTableFlow
                                            | Profile::StoryPaint
                                            | Profile::StoryPrimaryFace
                                    ) =>
                            {
                                direct_rgb(prop)?;
                            }
                            "w:u"
                                if !justified && matches!(profile, Profile::SectionedTableFlow) =>
                            {
                                attrs(prop, &["w:val"])?;
                                if prop.get("w:val") != Some("single") || !prop.children.is_empty()
                                {
                                    return Err("w:u requires an explicit single underline".into());
                                }
                            }
                            _ => return Err(format!("unsupported {}", prop.name)),
                        }
                    }
                } else {
                    content(child, Children::Empty)?;
                }
            }
            "w:rPr" => return Err("duplicate or misplaced w:rPr".into()),
            "w:t" => {
                attrs(child, &["xml:space"])?;
                content(child, Children::Text)?;
                if (justified || profile.is_story())
                    && child.children.iter().any(
                        |item| matches!(item, Content::Text(s) if s.chars().any(char::is_control)),
                    )
                {
                    return Err("unsupported control character in w:t".into());
                }
                match child.get("xml:space") {
                    Some("preserve") => (),
                    None | Some("default") => {
                        let mut pieces = child.children.iter().filter_map(|item| match item {
                            Content::Text(s) if !s.is_empty() => Some(s.as_str()),
                            _ => None,
                        });
                        let leading = pieces.clone().next().is_some_and(|s| s.starts_with(' '));
                        let trailing = pieces.next_back().is_some_and(|s| s.ends_with(' '));
                        if leading || trailing {
                            return Err("w:t boundary spaces require xml:space=\"preserve\"".into());
                        }
                    }
                    Some(_) => return Err("unsupported w:t xml:space value".into()),
                }
            }
            "w:br" => {
                attrs(child, &["w:type", "w:clear"])?;
                content(child, Children::Empty)?;
                if !matches!(child.get("w:clear"), None | Some("none")) {
                    return Err("unsupported w:br w:clear value".into());
                }
                if !matches!(child.get("w:type"), None | Some("textWrapping")) {
                    if justified {
                        return Err(
                            "only ordinary line breaks are supported in justified text".into()
                        );
                    }
                    match profile {
                        Profile::StoryFontSizes
                        | Profile::StoryPaint
                        | Profile::StoryPrimaryFace => {
                            return Err("only ordinary story line breaks are supported".into());
                        }
                        Profile::SectionedDirectFontFaces
                            if child.get("w:type") != Some("page") =>
                        {
                            return Err(
                                "unsupported inline break; expected an ordinary line break".into(),
                            );
                        }
                        _ => (),
                    }
                }
            }
            "w:cr" => {
                attrs(child, &[])?;
                content(child, Children::Empty)?;
            }
            "w:tab" if !justified && matches!(profile, Profile::SectionedTableFlow) => {
                attrs(child, &[])?;
                content(child, Children::Empty)?;
            }
            _ => return Err(format!("unsupported {}", child.name)),
        }
    }
    Ok(())
}

fn direct_rgb(prop: &Node) -> Check {
    attrs(prop, &["w:val"])?;
    // The typed run-format reader treats any property children as opaque.
    if !prop.children.is_empty() {
        return Err("unsupported content in w:color".into());
    }
    if !prop
        .get("w:val")
        .is_some_and(|value| value.len() == 6 && value.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("w:color requires an explicit six-digit RGB value".into());
    }
    Ok(())
}

fn section(props: &Node, profile: Profile) -> Check {
    use LayoutField::*;
    attrs(props, SECTION_IDS)?;
    content(props, Children::Elements)?;
    let mut slots = BTreeSet::new();
    for prop in props.elements() {
        let name = prop.name.as_str();
        let variant = if profile.allows_story_variants() && stories::reference_kind(prop).is_some()
        {
            Some(stories::verify_reference_shape(prop, profile)?)
        } else {
            None
        };
        if !slots.insert((name, variant)) {
            return Err(match variant {
                Some(variant) => {
                    format!("duplicate {name} of type {:?} in w:sectPr", variant.xml())
                }
                None => format!("duplicate {name} in w:sectPr"),
            });
        }
    }
    // Use the same lexical decoder as the typed view, but verify that it
    // produced a value for each explicit attribute rather than omitting it.
    let values = layout::inspect(Some(props), true);
    for prop in props.elements() {
        if matches!(profile, Profile::WeightedTable) {
            if stories::reference_kind(prop).is_some() {
                // The slot-aware pass above already checked this reference.
                continue;
            }
            if prop.name == "w:titlePg" {
                sectioned::on_off_switch(prop, "section property")?;
                continue;
            }
        }
        if profile.allows_sections() {
            if stories::reference_kind(prop).is_some() {
                if !profile.allows_story_variants() {
                    stories::verify_reference_shape(prop, profile)?;
                }
                continue;
            }
            if prop.name == "w:titlePg" {
                if profile.allows_story_variants() {
                    sectioned::on_off_switch(prop, "section property")?;
                } else {
                    sectioned::inactive_switch(prop, "section property")?;
                }
                continue;
            }
            if prop.name == "w:pgBorders" && matches!(profile, Profile::SectionedTableFlow) {
                page_borders::parse(prop)?;
                continue;
            }
            if prop.name == "w:lnNumType" && matches!(profile, Profile::SectionedTableFlow) {
                attrs(prop, &["w:start", "w:countBy", "w:distance", "w:restart"])?;
                if !prop.children.is_empty() {
                    return Err("unsupported content in w:lnNumType".into());
                }
                if !matches!(
                    values.get(&LineStart),
                    Some(LayoutValue::Integer(0..=32767))
                ) || !matches!(
                    values.get(&LineCountBy),
                    Some(LayoutValue::Integer(1..=100))
                ) || !matches!(values.get(&LineDistance), Some(LayoutValue::Integer(value)) if *value > 0)
                    || !matches!(values.get(&LineRestart), Some(LayoutValue::Token(mode)) if matches!(mode.as_str(), "newPage" | "newSection" | "continuous"))
                {
                    return Err("w:lnNumType requires explicit start, countBy, positive distance and restart".into());
                }
                continue;
            }
            if prop.name == "w:pgNumType" {
                // Only the full sectioned profile exposes logical page numbers.
                // Neither profile evaluates page fields.
                let logical = matches!(profile, Profile::SectionedTableFlow);
                let format = prop.get("w:fmt");
                if !(format == Some("decimal") || logical && format == Some("lowerRoman")) {
                    return Err(
                        "unsupported section property w:pgNumType: requires w:fmt supported by the layout profile".into(),
                    );
                }
                attrs(
                    prop,
                    if logical {
                        &["w:fmt", "w:start"]
                    } else {
                        &["w:fmt"]
                    },
                )?;
                if !prop.children.is_empty() {
                    return Err("unsupported content in w:pgNumType".into());
                }
                if prop.get("w:start").is_some()
                    && !matches!(values.get(&PageStart), Some(LayoutValue::Integer(value)) if *value > 0)
                {
                    return Err("w:pgNumType requires positive integer w:start".into());
                }
                continue;
            }
            if matches!(prop.name.as_str(), "w:formProt" | "w:textDirection") {
                // These unmodeled properties are inert only in their explicit default forms.
                attrs(prop, &["w:val"])?;
                if !prop.children.is_empty() {
                    return Err(format!("unsupported content in {}", prop.name));
                }
                if !matches!(
                    (prop.name.as_str(), prop.get("w:val")),
                    ("w:formProt", Some("0" | "false" | "off")) | ("w:textDirection", Some("lrTb"))
                ) {
                    return Err(format!("unsupported section property {}", prop.name));
                }
                continue;
            }
        }
        let fields: &[(&str, LayoutField)] = match prop.name.as_str() {
            "w:pgSz" => &[
                ("w:w", PageWidth),
                ("w:h", PageHeight),
                ("w:orient", Orientation),
            ],
            "w:pgMar" => &[
                ("w:left", MarginLeft),
                ("w:right", MarginRight),
                ("w:top", MarginTop),
                ("w:bottom", MarginBottom),
                ("w:header", MarginHeader),
                ("w:footer", MarginFooter),
                ("w:gutter", MarginGutter),
            ],
            "w:cols" => &[
                ("w:num", ColumnCount),
                ("w:space", ColumnSpace),
                ("w:sep", ColumnSeparator),
            ],
            "w:docGrid" => &[
                ("w:type", GridMode),
                ("w:linePitch", GridPitch),
                ("w:charSpace", GridCharSpace),
            ],
            "w:type" => &[("w:val", SectionType)],
            "w:vAlign" => &[("w:val", VerticalAlign)],
            "w:titlePg" => &[("w:val", TitlePage)],
            "w:bidi" => &[("w:val", Bidi)],
            "w:rtlGutter" => &[("w:val", RtlGutter)],
            _ => return Err(format!("unsupported section property {}", prop.name)),
        };
        content(prop, Children::Empty)?;
        for (name, value) in &prop.attrs {
            if name.declaration().is_some() {
                continue;
            }
            if prop.name == "w:cols"
                && name == "w:equalWidth"
                && matches!(value.as_str(), "true" | "on" | "1")
            {
                continue;
            }
            let Some((_, field)) = fields.iter().find(|(key, _)| name == *key) else {
                return Err(format!("unsupported {} attribute {name}", prop.name));
            };
            if !values.contains_key(field) {
                return Err(format!("unreadable {} attribute {name}", prop.name));
            }
        }
        if let [("w:val", field)] = fields
            && !values.contains_key(field)
        {
            return Err(format!("unreadable section property {}", prop.name));
        }
    }
    Ok(())
}

fn direct_section_properties(body: &Node) -> impl Iterator<Item = &Node> {
    body.elements()
        .filter_map(|block| match block.name.as_str() {
            "w:sectPr" => Some(block),
            "w:p" => block.child("w:pPr")?.child("w:sectPr"),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn hyphenation_document(
        body: &str,
        styles: &str,
        settings: &str,
    ) -> ImportedDocument {
        let mut package = ImportedDocument::open(include_bytes!("../../assets/default.docx"))
            .unwrap()
            .package;
        for (part, root, inner) in [
            ("word/document.xml", "document", body),
            ("word/styles.xml", "styles", styles),
            ("word/settings.xml", "settings", settings),
        ] {
            let xml = format!("<w:{root} xmlns:w='{}'>{inner}</w:{root}>", crate::xml::W);
            package
                .put(part, Node::parse(xml.as_bytes()).unwrap())
                .unwrap();
        }
        let bytes = crate::opc::PackagePlan::new(package)
            .unwrap()
            .to_bytes()
            .unwrap();
        ImportedDocument::open(&bytes).unwrap()
    }

    const HYPHENATION_BODY: &str = "<w:body><w:p><w:r><w:t>Hyphenation</w:t></w:r>\
        <w:r><w:rPr><w:sz w:val='27'/></w:rPr><w:t xml:space='preserve'> unchanged</w:t></w:r></w:p>\
        <w:sectPr/></w:body>";

    fn hyphenation_defaults(props: &str) -> String {
        format!(
            "<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val='21'/></w:rPr></w:rPrDefault>\
             <w:pPrDefault><w:pPr>{props}</w:pPr></w:pPrDefault></w:docDefaults>"
        )
    }

    #[test]
    fn inherited_spacing_validates_selected_ancestors_even_when_overridden() {
        let body = "<w:body><w:p><w:pPr><w:pStyle w:val='Leaf'/>\
                    <w:spacing w:before='0' w:line='400' w:lineRule='atLeast'/></w:pPr>\
                    <w:r><w:t>Body</w:t></w:r></w:p><w:sectPr/></w:body>";
        let styles = |base| {
            format!(
                "{}<w:style w:styleId='Base'><w:pPr>{base}</w:pPr></w:style>\
                 <w:style w:styleId='Leaf'><w:basedOn w:val='Base'/><w:pPr>\
                 <w:spacing w:after='0'/></w:pPr></w:style>\
                 <w:style w:styleId='Unused'><w:pPr><w:contextualSpacing/></w:pPr></w:style>",
                hyphenation_defaults("<w:spacing w:after='200' w:line='276' w:lineRule='auto'/>")
            )
        };
        let doc = hyphenation_document(body, &styles("<w:spacing w:before='40'/>"), "");
        let expected = Some(ResolvedParagraphSpacing {
            before_twips: Some(0),
            after_twips: Some(0),
            line: Some(ResolvedLineSpacing::Minimum(400)),
        });
        assert_eq!(
            resolve_sectioned_table_flow(&doc, 768)
                .unwrap()
                .paragraph_spacing,
            [expected]
        );
        assert_eq!(
            resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap()[0].spacing,
            expected
        );
        // The other sectioned sizes-only profile must not discard the defaults.
        assert!(resolve_sectioned_font_sizes(&doc, 768).is_err());

        for (base, diagnostic) in [
            ("<w:spacing w:line='276'/>", "explicit supported lineRule"),
            (
                "<w:spacing w:lineRule='auto'/>",
                "explicit supported lineRule",
            ),
            ("<w:spacing w:line='239' w:lineRule='auto'/>", ">= 240"),
            (
                "<w:spacing w:line='276' w:lineRule='exact'/>",
                "explicit supported lineRule",
            ),
            (
                "<w:spacing w:line='276' w:lineRule='atLeast'/>",
                "explicit supported lineRule",
            ),
            ("<w:spacing w:afterAutospacing='0'/>", "w:afterAutospacing"),
            ("<w:spacing w:beforeLines='0'/>", "w:beforeLines"),
            ("<w:spacing w:after='-1'/>", "w:after >= 0"),
            ("<w:spacing/><w:spacing/>", "duplicate w:spacing"),
            ("<w:contextualSpacing/>", "w:contextualSpacing"),
        ] {
            let doc = hyphenation_document(body, &styles(base), "");
            for error in [
                resolve_sectioned_table_flow(&doc, 768).unwrap_err(),
                resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap_err(),
            ] {
                let message = error.to_string();
                assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
                assert!(message.contains("paragraph style \"Base\""), "{message}");
                assert!(message.contains(diagnostic), "{message}");
            }
        }
    }

    fn sectioned_size_results(doc: &ImportedDocument) -> [Result<Vec<ResolvedParagraphSizes>>; 2] {
        [
            resolve_sectioned_font_sizes(doc, 640),
            resolve_sectioned_table_flow(doc, 640).map(|flow| flow.paragraphs),
        ]
    }

    fn expect_hyphenation_error(doc: &ImportedDocument, expected: &str) {
        for result in sectioned_size_results(doc) {
            let error = result.unwrap_err();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn explicit_document_default_suppression_preserves_sectioned_sizes() {
        let body = HYPHENATION_BODY;
        let control = hyphenation_document(body, &hyphenation_defaults(""), "");
        let expected = resolve_font_sizes(&control, 640).unwrap();
        assert_eq!(expected[0].default_size, 672);
        assert_eq!(expected[0].run_sizes, [672, 864]);
        for result in sectioned_size_results(&control) {
            assert_eq!(result.unwrap(), expected);
        }
        for value in ["1", "true", "on"] {
            let styles = hyphenation_defaults(&format!("<w:suppressAutoHyphens w:val='{value}'/>"));
            for settings in [
                "",
                "<w:autoHyphenation/>",
                "<w:autoHyphenation w:val='true'/>",
            ] {
                let doc = hyphenation_document(body, &styles, settings);
                for result in sectioned_size_results(&doc) {
                    assert_eq!(result.unwrap(), expected);
                }
                let legacy = resolve_font_sizes(&doc, 640).unwrap_err();
                assert_eq!(legacy.rule(), Some(Rule::UnsupportedProfile));
                assert_eq!(
                    legacy.to_string(),
                    "styles: unsupported w:suppressAutoHyphens in w:pPr"
                );
            }
        }
    }

    #[test]
    fn suppression_rejects_invalid_values_content_and_scope() {
        for prop in [
            "<w:suppressAutoHyphens/>",
            "<w:suppressAutoHyphens w:val='0'/>",
            "<w:suppressAutoHyphens w:val='false'/>",
            "<w:suppressAutoHyphens w:val='off'/>",
            "<w:suppressAutoHyphens w:val='True'/>",
            "<w:suppressAutoHyphens val='1'/>",
            "<w:suppressAutoHyphens w:val='1' w:extra='1'/>",
            "<w:suppressAutoHyphens w:val='1'><w:p/></w:suppressAutoHyphens>",
            "<w:suppressAutoHyphens w:val='1'> </w:suppressAutoHyphens>",
            "<w:suppressAutoHyphens w:val='1'><!-- opaque --></w:suppressAutoHyphens>",
            "<w:suppressAutoHyphens w:val='1'/><w:suppressAutoHyphens w:val='on'/>",
        ] {
            let doc = hyphenation_document(HYPHENATION_BODY, &hyphenation_defaults(prop), "");
            expect_hyphenation_error(&doc, "w:suppressAutoHyphens");
        }
        let prop = "<w:suppressAutoHyphens w:val='1'/>";
        let styles = hyphenation_defaults(prop);
        for (styles, expected) in [
            (
                hyphenation_defaults(&format!("{prop}<w:keepLines w:val='0'/>")),
                "styles: unsupported w:keepLines in w:pPr",
            ),
            (
                format!(
                    "{styles}<w:style w:type='paragraph' w:styleId='Normal' w:default='1'>\
                    <w:pPr>{prop}</w:pPr></w:style>"
                ),
                "paragraph style \"Normal\": unsupported w:suppressAutoHyphens in w:pPr",
            ),
        ] {
            let doc = hyphenation_document(HYPHENATION_BODY, &styles, "");
            expect_hyphenation_error(&doc, expected);
        }
        for body in [
            format!("<w:body><w:p><w:pPr>{prop}</w:pPr></w:p><w:sectPr/></w:body>"),
            format!("<w:body><w:p/><w:sectPr>{prop}</w:sectPr></w:body>"),
            format!("<w:body><w:p><w:pPr><w:sectPr>{prop}</w:sectPr></w:pPr></w:p><w:p/></w:body>"),
        ] {
            let doc = hyphenation_document(&body, &styles, "");
            expect_hyphenation_error(&doc, "w:suppressAutoHyphens");
        }
    }

    #[test]
    fn auto_hyphenation_cannot_be_enabled_without_document_default_suppression() {
        let body = HYPHENATION_BODY;
        for value in ["", " w:val='1'", " w:val='true'", " w:val='on'"] {
            let doc = hyphenation_document(body, "", &format!("<w:autoHyphenation{value}/>"));
            expect_hyphenation_error(
                &doc,
                "word/settings.xml: unsupported active setting w:autoHyphenation",
            );
        }
        for value in ["0", "false", "off"] {
            let doc =
                hyphenation_document(body, "", &format!("<w:autoHyphenation w:val='{value}'/>"));
            for result in sectioned_size_results(&doc) {
                assert!(result.is_ok());
            }
        }
        let styles = hyphenation_defaults("<w:suppressAutoHyphens w:val='on'/>");
        for settings in [
            "<w:autoHyphenation w:val='True'/>",
            "<w:autoHyphenation w:val='off' w:extra='1'/>",
            "<w:autoHyphenation w:val='off'><w:p/></w:autoHyphenation>",
            "<w:autoHyphenation w:val='off'/><w:autoHyphenation w:val='off'/>",
        ] {
            let doc = hyphenation_document(body, &styles, settings);
            expect_hyphenation_error(&doc, "w:autoHyphenation");
        }
    }

    fn check_body(body: &str) -> Result<()> {
        check_body_for(body, false)
    }

    fn check_body_for(body: &str, allow_direct: bool) -> Result<()> {
        let source = format!(
            "<w:document xmlns:w='{}' \
                xmlns:w14='http://schemas.microsoft.com/office/word/2010/wordml' \
                xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006' \
                mc:Ignorable='w14'><w:body>{body}</w:body></w:document>",
            crate::xml::W,
        );
        verify_document(&Node::parse(source.as_bytes())?, allow_direct)
    }

    #[test]
    fn direct_justification_only_admits_ordinary_sectioned_body_runs() {
        let parse = |props: &str, inlines: &str| {
            Node::parse(
                format!(
                    "<w:p xmlns:w='{}'><w:pPr>{props}</w:pPr>{inlines}</w:p>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let align = "<w:jc w:val='both'/>";
        let valid = parse(
            align,
            "<w:r><w:rPr><w:sz w:val='30'/></w:rPr><w:t>A B</w:t>\
             <w:br/><w:t>C D</w:t><w:br w:type='textWrapping' w:clear='none'/><w:cr/></w:r>",
        );
        paragraph(&valid, Profile::SectionedTableFlow).unwrap();
        for profile in [
            Profile::Plain,
            Profile::Direct,
            Profile::FontSizes,
            Profile::DirectFontFaces,
            Profile::SectionedDirectFontFaces,
            Profile::SectionedFontSizes,
            Profile::StoryFontSizes,
            Profile::StoryPaint,
            Profile::CellFontSizes,
        ] {
            assert!(paragraph(&valid, profile).is_err());
        }
        for (props, inlines, message) in [
            ("<w:jc w:val='left'/>", "", "duplicate w:jc"),
            ("<w:numPr/>", "", "w:numPr"),
            ("<w:tabs/>", "", "w:tabs"),
            ("", "<w:r><w:tab/></w:r>", "w:tab"),
            ("", "<w:r><w:t>A&#9;B</w:t></w:r>", "control character"),
            (
                "",
                "<w:r><w:br w:type='page'/></w:r>",
                "ordinary line breaks",
            ),
            (
                "",
                "<w:r><w:br w:type='column'/></w:r>",
                "ordinary line breaks",
            ),
            ("", "<w:r><w:br w:clear='all'/></w:r>", "w:br w:clear"),
            (
                "",
                "<w:r><w:footnoteReference w:id='1'/></w:r>",
                "w:footnoteReference",
            ),
            ("", "<w:hyperlink/>", "w:hyperlink"),
            ("", "<w:bookmarkStart/>", "w:bookmarkStart"),
            ("", "<w:fldSimple/>", "w:fldSimple"),
            (
                "",
                "<w:r><w:fldChar w:fldCharType='begin'/></w:r>",
                "w:fldChar",
            ),
            ("", "<w:r><w:drawing/></w:r>", "w:drawing"),
            ("", "<w:ins/>", "w:ins"),
            ("", "<w:del/>", "w:del"),
            ("", "<w:sdt/>", "w:sdt"),
            (
                "",
                "<w:r><w:rPr><w:color w:val='AABBCC'/></w:rPr></w:r>",
                "w:color",
            ),
            ("", "<w:r><w:rPr><w:u w:val='single'/></w:rPr></w:r>", "w:u"),
        ] {
            let invalid = parse(&format!("{align}{props}"), inlines);
            let error = paragraph(&invalid, Profile::SectionedTableFlow).unwrap_err();
            assert!(error.contains(message), "{props}{inlines}: {error}");
        }
    }

    #[test]
    fn justification_is_not_inherited_from_defaults_or_style_ancestors() {
        let body = "<w:body><w:p><w:r><w:t>A B</w:t></w:r></w:p><w:sectPr/></w:body>";
        let defaults = hyphenation_defaults("<w:jc w:val='both'/>");
        let ancestor = "<w:style w:type='paragraph' w:styleId='Normal' w:default='1'>\
            <w:basedOn w:val='Base'/></w:style>\
            <w:style w:type='paragraph' w:styleId='Base'>\
            <w:pPr><w:jc w:val='both'/></w:pPr></w:style>";
        for styles in [defaults.as_str(), ancestor] {
            let doc = hyphenation_document(body, styles, "");
            let error = resolve_sectioned_table_flow(&doc, 768).unwrap_err();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
            assert!(error.to_string().contains("w:pPr"), "{error}");
        }
    }

    #[test]
    fn only_sectioned_profiles_accept_explicit_decimal_page_numbering() {
        let root = |body| {
            Node::parse(
                format!(
                    "<w:document xmlns:w='{}'><w:body>{body}</w:body></w:document>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let decimal = "<w:pgNumType w:fmt='decimal'/>";
        for profile in [Profile::SectionedFontSizes, Profile::SectionedTableFlow] {
            for (property, expected) in [
                (decimal, None),
                ("<w:pgNumType/>", Some("requires w:fmt")),
                ("<w:pgNumType fmt='decimal'/>", Some("requires w:fmt")),
                (
                    "<w:pgNumType w:fmt='lowerRoman'/>",
                    (!matches!(profile, Profile::SectionedTableFlow)).then_some("requires w:fmt"),
                ),
                ("<w:pgNumType w:fmt='Decimal'/>", Some("requires w:fmt")),
                (
                    "<w:pgNumType w:fmt='decimal' w:start='1'/>",
                    (!matches!(profile, Profile::SectionedTableFlow))
                        .then_some("attribute w:start"),
                ),
                (
                    "<w:pgNumType w:fmt='decimal' w:start='0'/>",
                    Some(if matches!(profile, Profile::SectionedTableFlow) {
                        "requires positive integer w:start"
                    } else {
                        "attribute w:start"
                    }),
                ),
                (
                    "<w:pgNumType w:fmt='decimal' w:chapStyle='1'/>",
                    Some("attribute w:chapStyle"),
                ),
                (
                    "<w:pgNumType w:fmt='decimal' w:chapSep='hyphen'/>",
                    Some("attribute w:chapSep"),
                ),
                (
                    "<w:pgNumType w:fmt='decimal' fmt='decimal'/>",
                    Some("attribute fmt"),
                ),
                (
                    "<w:pgNumType w:fmt='decimal'><w:p/></w:pgNumType>",
                    Some("unsupported content"),
                ),
                (
                    "<w:pgNumType w:fmt='decimal'>text</w:pgNumType>",
                    Some("unsupported content"),
                ),
                (
                    "<w:pgNumType w:fmt='decimal'> <!-- comment --></w:pgNumType>",
                    Some("unsupported content"),
                ),
                (
                    "<w:pgNumType w:fmt='decimal'/><w:pgNumType w:fmt='decimal'/>",
                    Some("duplicate w:pgNumType"),
                ),
            ] {
                for body in [
                    format!("<w:p/><w:sectPr>{property}</w:sectPr>"),
                    format!("<w:p><w:pPr><w:sectPr>{property}</w:sectPr></w:pPr></w:p><w:p/>"),
                ] {
                    let root = root(body);
                    let result = verify_document_profile(&root, profile);
                    if let Some(expected) = expected {
                        let error = result.unwrap_err();
                        assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
                        assert!(error.to_string().contains(expected), "{property}: {error}");
                    } else {
                        result.unwrap();
                    }
                }
            }
        }
        let terminal = root(format!("<w:p/><w:sectPr>{decimal}</w:sectPr>"));
        for profile in [Profile::Plain, Profile::Direct, Profile::FontSizes] {
            let error = verify_document_profile(&terminal, profile).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("unsupported section property w:pgNumType")
            );
        }
    }

    #[test]
    fn line_numbering_requires_complete_direct_section_properties() {
        let document = |property: &str| {
            Node::parse(
                format!(
                    "<w:document xmlns:w='{}'><w:body><w:p/><w:sectPr>{property}</w:sectPr></w:body></w:document>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        for restart in ["newPage", "newSection", "continuous"] {
            let root = document(&format!(
                "<w:lnNumType w:start='0' w:countBy='2' w:distance='240' w:restart='{restart}'/>"
            ));
            verify_document_profile(&root, Profile::SectionedTableFlow).unwrap();
            assert!(verify_document_profile(&root, Profile::SectionedFontSizes).is_err());
        }
        for invalid in [
            "<w:lnNumType/>",
            "<w:lnNumType w:start='32768' w:countBy='2' w:distance='240' w:restart='newPage'/>",
            "<w:lnNumType w:start='0' w:countBy='0' w:distance='240' w:restart='newPage'/>",
            "<w:lnNumType w:start='0' w:countBy='2' w:distance='0' w:restart='newPage'/>",
            "<w:lnNumType w:start='0' w:countBy='2' w:distance='240' w:restart='other'/>",
            "<w:lnNumType w:start='0' w:countBy='2' distance='240' w:restart='newPage'/>",
            "<w:lnNumType w:start='0' w:countBy='2' w:distance='240' w:restart='newPage'><w:p/></w:lnNumType>",
        ] {
            let error = verify_document_profile(&document(invalid), Profile::SectionedTableFlow)
                .unwrap_err();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile), "{invalid}");
        }
    }

    #[test]
    fn only_sectioned_profiles_accept_explicit_inactive_protection_and_default_direction() {
        let root = |body: &str| {
            Node::parse(
                format!(
                    "<w:document xmlns:w='{}'><w:body>{body}</w:body></w:document>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let defaults = [
            ("w:formProt", "<w:formProt w:val='0'/>"),
            ("w:formProt", "<w:formProt w:val='false'/>"),
            ("w:formProt", "<w:formProt w:val='off'/>"),
            ("w:textDirection", "<w:textDirection w:val='lrTb'/>"),
        ];
        let invalid = [
            ("w:formProt", "<w:formProt/>"),
            ("w:formProt", "<w:formProt w:val='1'/>"),
            ("w:formProt", "<w:formProt w:val='true'/>"),
            ("w:formProt", "<w:formProt w:val='on'/>"),
            ("w:formProt", "<w:formProt w:val='False'/>"),
            ("w:formProt", "<w:formProt val='false'/>"),
            ("w:formProt", "<w:formProt w:val='off' w:extra='0'/>"),
            ("w:formProt", "<w:formProt w:val='0'><w:p/></w:formProt>"),
            ("w:formProt", "<w:formProt w:val='0'> </w:formProt>"),
            (
                "w:formProt",
                "<w:formProt w:val='0'/><w:formProt w:val='off'/>",
            ),
            ("w:textDirection", "<w:textDirection/>"),
            ("w:textDirection", "<w:textDirection w:val='tbRl'/>"),
            ("w:textDirection", "<w:textDirection w:val='lr'/>"),
            ("w:textDirection", "<w:textDirection val='lrTb'/>"),
            (
                "w:textDirection",
                "<w:textDirection w:val='lrTb' val='lrTb'/>",
            ),
            (
                "w:textDirection",
                "<w:textDirection w:val='lrTb'><w:p/></w:textDirection>",
            ),
            (
                "w:textDirection",
                "<w:textDirection w:val='lrTb'><!-- opaque --></w:textDirection>",
            ),
            (
                "w:textDirection",
                "<w:textDirection w:val='lrTb'/><w:textDirection w:val='lrTb'/>",
            ),
        ];
        for profile in [Profile::SectionedFontSizes, Profile::SectionedTableFlow] {
            for (accepted, cases) in [(true, defaults.as_slice()), (false, invalid.as_slice())] {
                for &(name, property) in cases {
                    for body in [
                        format!("<w:p/><w:sectPr>{property}</w:sectPr>"),
                        format!("<w:p><w:pPr><w:sectPr>{property}</w:sectPr></w:pPr></w:p><w:p/>"),
                    ] {
                        let root = root(&body);
                        let result = verify_document_profile(&root, profile);
                        if accepted {
                            result.unwrap_or_else(|error| panic!("{property}: {error}"));
                        } else {
                            let error = result.expect_err(property);
                            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
                            assert!(error.to_string().contains(name), "{property}: {error}");
                        }
                    }
                }
            }
        }
        for (name, property) in defaults {
            let terminal = root(&format!("<w:p/><w:sectPr>{property}</w:sectPr>"));
            for profile in [Profile::Plain, Profile::Direct, Profile::FontSizes] {
                let error = verify_document_profile(&terminal, profile).unwrap_err();
                assert!(
                    error
                        .to_string()
                        .contains(&format!("unsupported section property {name}"))
                );
            }
        }
    }

    #[test]
    fn direct_spacing_requires_a_positive_explicit_minimum() {
        let paragraph = |spacing| {
            format!("<w:p><w:pPr><w:spacing {spacing}/></w:pPr><w:r><w:t>Body</w:t></w:r></w:p>")
        };
        let valid = paragraph("w:line='400' w:lineRule='atLeast'");
        assert!(check_body_for(&valid, true).is_ok());
        assert!(check_body_for(&valid, false).is_err());
        for bad in [
            "w:line='400'",
            "w:lineRule='atLeast'",
            "w:line='0' w:lineRule='atLeast'",
            "w:line='400' w:lineRule='exact'",
            "w:line='240' w:lineRule='auto'",
        ] {
            assert!(check_body_for(&paragraph(bad), true).is_err(), "{bad}");
        }
    }

    #[test]
    fn explicit_auto_spacing_is_guarded_by_profile() {
        let body = |spacing| {
            Node::parse(
                format!(
                    "<w:document xmlns:w='{}'><w:body><w:p><w:pPr><w:spacing {spacing}/></w:pPr>\
                     <w:r><w:t>Body</w:t></w:r></w:p><w:sectPr/></w:body></w:document>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let valid = body("w:line='300' w:lineRule='auto'");
        assert!(verify_document_profile(&valid, Profile::FontSizes).is_ok());
        for (format, expected) in [
            (
                crate::ParagraphFormat {
                    line_height: Some(crate::LineHeight::Multiple(1.5)),
                    spacing_before: Some(6.),
                    spacing_after: Some(8.),
                    ..Default::default()
                },
                360,
            ),
            (
                crate::ParagraphFormat {
                    line_spacing: Some(1.25),
                    ..Default::default()
                },
                300,
            ),
        ] {
            let props = crate::ooxml::wordprocessing::format::paragraph(&format, 20.).unwrap();
            assert!(paragraph_properties(&props, Profile::FontSizes).is_ok());
            assert_eq!(
                layout::inspect(Some(&props), false).get(&LayoutField::LineHeight),
                Some(&crate::editor::LayoutValue::Integer(expected))
            );
        }
        for profile in [
            Profile::Plain,
            Profile::Direct,
            Profile::DirectFontFaces,
            Profile::SectionedFontSizes,
        ] {
            assert!(verify_document_profile(&valid, profile).is_err());
        }
        // The raw sectioned body guard defers the decision to style resolution.
        assert!(verify_document_profile(&valid, Profile::SectionedTableFlow).is_ok());
        assert!(verify_document_profile(&valid, Profile::SectionedDirectFontFaces).is_ok());
        let direct_only = hyphenation_document(
            "<w:body><w:p><w:pPr><w:spacing w:line='300' w:lineRule='auto'/></w:pPr>\
             <w:r><w:t>Body</w:t></w:r></w:p><w:sectPr/></w:body>",
            &hyphenation_defaults("<w:spacing w:after='200'/>"),
            "",
        );
        assert_eq!(
            resolve_sectioned_direct_font_faces(&direct_only, 768, "Primary")
                .unwrap_err()
                .to_string(),
            "body block 0: expected explicit positive atLeast line spacing"
        );
        for bad in [
            "w:line='300'",
            "w:lineRule='auto'",
            "w:line='0' w:lineRule='auto'",
            "w:line='239' w:lineRule='auto'",
            "w:line='300pt' w:lineRule='auto'",
            "w:line='300' w:lineRule='exact'",
            "w:line='300' w:lineRule='auto' w:afterLines='0'",
        ] {
            let error = verify_document_profile(&body(bad), Profile::FontSizes).unwrap_err();
            assert_eq!(
                error.rule(),
                Some(Rule::UnsupportedProfile),
                "{bad}: {error}"
            );
        }
    }

    #[test]
    fn working_text_reuses_scalar_edit_eligibility_but_refuses_split_runs() {
        let body = Node::parse(
            format!(
                "<w:body xmlns:w='{}'>\
                 <w:p><w:r><w:t>A😀</w:t></w:r></w:p><w:p/><w:p><w:r><w:t/></w:r></w:p>\
                 <w:p><w:r><w:t>A</w:t></w:r><w:r><w:t>B</w:t></w:r></w:p>\
                 <w:p><w:r><w:br/></w:r></w:p><w:p><!-- retained --><w:r><w:t>A</w:t></w:r></w:p>\
                 </w:body>",
                crate::xml::W
            )
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(super::super::ranges::working_text(&body, 0).unwrap(), "A😀");
        for index in [1, 2] {
            assert_eq!(
                super::super::ranges::working_text(&body, index).unwrap(),
                ""
            );
        }
        for index in [3, 4, 5, 6] {
            assert!(super::super::ranges::working_text(&body, index).is_err());
        }
        assert!(validate_working_text("e\u{301} 😀").is_ok());
        assert!(validate_working_text("").is_ok());
        for invalid in ["a\tb", "a\nb", "a\rb", "\0"] {
            assert!(validate_working_text(invalid).is_err());
        }
    }

    #[test]
    fn refuses_paragraph_and_run_markup_omitted_from_typed_views() {
        let cases = [
            (
                "<w:pPr><w:ind w:start='100'/></w:pPr>",
                "unsupported paragraph property w:ind",
            ),
            (
                "<w:pPr><w:spacing w:afterLines='100'/></w:pPr>",
                "unsupported paragraph property w:spacing",
            ),
            (
                "<w:pPr><w:textDirection w:val='tbRl'/></w:pPr>",
                "unsupported paragraph property w:textDirection",
            ),
            (
                "<w:pPr><w:rPr><w:sz w:val='36'/></w:rPr></w:pPr>",
                "unsupported content in w:rPr",
            ),
            (
                "<w:pPr><w:bidi w:val='maybe'/></w:pPr>",
                "unreadable paragraph property w:bidi",
            ),
            (
                "<w:pPr><w:jc w:val='left'/><w:jc w:val='center'/></w:pPr>",
                "duplicate w:jc in w:pPr",
            ),
            ("<w:pPr/><w:pPr/>", "duplicate or misplaced w:pPr"),
            ("<w:r w14:unknown='1'/>", "unsupported w:r attribute"),
            (
                "<w:r><w:t w:val='extra'>word</w:t></w:r>",
                "unsupported w:t attribute w:val",
            ),
            (
                "<w:r><w:t> word </w:t></w:r>",
                "w:t boundary spaces require xml:space",
            ),
            (
                "<w:r><w:br><w:t>hidden</w:t></w:br></w:r>",
                "unsupported content in w:br",
            ),
        ];
        for (markup, expected) in cases {
            let err = check_body(&format!("<w:p>{markup}</w:p><w:sectPr/>"))
                .unwrap_err()
                .to_string();
            assert!(err.contains(expected), "{markup}: {err}");
        }
    }

    #[test]
    fn single_underline_is_allowed_only_with_direct_sectioned_run_format() {
        let run_with = |format| {
            Node::parse(
                format!(
                    "<w:r xmlns:w='{}'><w:rPr>{format}</w:rPr><w:t>Body</w:t></w:r>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let valid = run_with("<w:u w:val='single'/>");
        assert!(run(&valid, Profile::SectionedTableFlow).is_ok());
        assert!(run(&valid, Profile::FontSizes).is_err());
        assert!(run(&valid, Profile::StoryFontSizes).is_err());
        assert!(run(&valid, Profile::CellFontSizes).is_err());
        for bad in [
            "<w:u/>",
            "<w:u w:val='double'/>",
            "<w:u w:val='single' w:color='112233'/>",
            "<w:u w:val='single'/><w:u w:val='single'/>",
        ] {
            assert!(
                run(&run_with(bad), Profile::SectionedTableFlow).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn direct_rgb_is_allowed_only_in_painted_body_and_story_runs() {
        let parse_paragraph = |props: &str| {
            Node::parse(
                format!(
                    "<w:p xmlns:w='{}'><w:r><w:rPr>{props}</w:rPr><w:t>A</w:t></w:r></w:p>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let valid = parse_paragraph("<w:color w:val='fF00aB'/>");
        paragraph(&valid, Profile::SectionedTableFlow).unwrap();
        paragraph(&valid, Profile::StoryPaint).unwrap();
        let (format, _, opaque) = super::super::run_format::inspect(valid.child("w:r").unwrap());
        assert_eq!(format.color, Some(crate::Color::Rgb([255, 0, 171])));
        assert!(!opaque);
        for profile in [
            Profile::Plain,
            Profile::Direct,
            Profile::FontSizes,
            Profile::SectionedFontSizes,
            Profile::StoryFontSizes,
            Profile::CellFontSizes,
        ] {
            assert!(paragraph(&valid, profile).is_err());
        }
        for invalid in [
            "<w:color/>",
            "<w:color w:val='auto'/>",
            "<w:color w:val='#112233'/>",
            "<w:color w:val='11223g'/>",
            "<w:color w:val='112233' w:themeColor='accent1'/>",
            "<w:color w:val='112233' w:themeTint='00'/>",
            "<w:color w:val='112233' w:themeShade='ff'/>",
            "<w:color w:val='112233' extra='1'/>",
            "<w:color w:val='112233'> <!-- opaque --> </w:color>",
            "<w:color w:val='112233'><w:sz/></w:color>",
            "<w:color w:val='112233'/><w:color w:val='112233'/>",
        ] {
            for profile in [Profile::SectionedTableFlow, Profile::StoryPaint] {
                let error = paragraph(&parse_paragraph(invalid), profile).unwrap_err();
                assert!(error.contains("w:color"), "{invalid}: {error}");
            }
        }
        for unsupported in [
            "<w:u w:val='single'/>",
            "<w:b/>",
            "<w:rStyle w:val='Emphasis'/>",
        ] {
            let input = parse_paragraph(&format!("<w:color w:val='112233'/>{unsupported}"));
            assert!(paragraph(&input, Profile::StoryPaint).is_err());
        }
    }

    #[test]
    fn refuses_columns_and_section_markup_omitted_from_typed_views() {
        let cases = [
            (
                "<w:cols><w:col w:w='300'/></w:cols>",
                "unsupported content in w:cols",
            ),
            (
                "<w:cols w:equalWidth='false'/>",
                "unsupported w:cols attribute w:equalWidth",
            ),
            ("<w:cols w:num='0'/>", "unreadable w:cols attribute w:num"),
            (
                "<w:cols/><w:cols w:num='2'/>",
                "duplicate w:cols in w:sectPr",
            ),
            (
                "<w:docGrid w:type='unknown'/>",
                "unreadable w:docGrid attribute w:type",
            ),
            (
                "<w:pgMar w:gutter='bogus'/>",
                "unreadable w:pgMar attribute w:gutter",
            ),
            (
                "<w:sectPrChange/>",
                "unsupported section property w:sectPrChange",
            ),
        ];
        for (markup, expected) in cases {
            let err = check_body(&format!("<w:sectPr>{markup}</w:sectPr>"))
                .unwrap_err()
                .to_string();
            assert!(err.contains(expected), "{markup}: {err}");
        }
        let err = check_body("<w:sectPr/><w:sectPr/>")
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("section properties must be unique and terminal"),
            "{err}"
        );
    }

    #[test]
    fn accepts_known_non_layout_metadata_and_neutral_attributes() {
        check_body(
            "<!-- XML comments have no layout -->\
             <w:p w14:paraId='3ABC34D0' w14:textId='77777777' w:rsidRDefault='00FC693F'>\
             <w:pPr><w:jc w:val='left'/><w:bidi w:val='false'/><w:rPr/></w:pPr>\
             <w:r w:rsidRPr='00FC693F'><w:t xml:space='preserve'> words </w:t>\
             <w:br w:type='textWrapping' w:clear='none'/><w:cr/></w:r></w:p>\
             <w:sectPr w:rsidSect='00034616'><w:cols w:equalWidth='1'/>\
             <w:docGrid w:linePitch='360'/></w:sectPr>",
        )
        .unwrap();
    }

    #[test]
    fn direct_spacing_allows_only_unambiguous_nonnegative_twips() {
        let body = |spacing| format!("<w:p><w:pPr>{spacing}</w:pPr></w:p><w:sectPr/>");
        let direct = body("<w:spacing w:before='0' w:after='13'/>");
        check_body_for(&direct, true).unwrap();
        assert!(check_body(&direct).is_err());
        for (spacing, expected) in [
            (
                "<w:spacing w:before='-1'/>",
                "unreadable w:spacing attribute w:before",
            ),
            (
                "<w:spacing w:after='abc'/>",
                "unreadable w:spacing attribute w:after",
            ),
            (
                "<w:spacing w:beforeAutospacing='1'/>",
                "unsupported w:spacing attribute w:beforeAutospacing",
            ),
            (
                "<w:spacing w:before='1'/><w:spacing w:after='2'/>",
                "duplicate w:spacing",
            ),
        ] {
            let err = check_body_for(&body(spacing), true)
                .unwrap_err()
                .to_string();
            assert!(err.contains(expected), "{spacing}: {err}");
        }
    }

    #[test]
    fn direct_indent_accepts_only_unambiguous_nonnegative_twip_magnitudes() {
        let body = |indent: &str| format!("<w:p><w:pPr>{indent}</w:pPr></w:p><w:sectPr/>");
        for attrs in [
            "w:left='2' w:hanging='2'",
            "w:right='5' w:firstLine='4'",
            "w:hanging='0'",
        ] {
            let direct = body(&format!("<w:ind {attrs}/>"));
            check_body_for(&direct, true).unwrap();
            assert!(check_body(&direct).is_err());
        }
        for (indent, expected) in [
            (
                "<w:ind w:left='1' w:hanging='2'/>",
                "hanging indent crosses",
            ),
            (
                "<w:ind w:left='2' w:hanging='-1'/>",
                "negative w:ind attribute w:hanging",
            ),
            (
                "<w:ind w:firstLine='-1'/>",
                "negative w:ind attribute w:firstLine",
            ),
            (
                "<w:ind w:firstLine='0' w:hanging='0'/>",
                "cannot contain both",
            ),
            (
                "<w:ind w:left='10' w:leftChars='100'/>",
                "unsupported w:ind attribute w:leftChars",
            ),
            (
                "<w:ind w:start='10'/>",
                "unsupported w:ind attribute w:start",
            ),
            ("<w:ind w:left='1in'/>", "unreadable w:ind attribute w:left"),
            ("<w:ind w:left='1'/><w:ind w:right='2'/>", "duplicate w:ind"),
            (
                "<w:ind w:left='1'><w:pPrChange/></w:ind>",
                "unsupported content in w:ind",
            ),
        ] {
            let err = check_body_for(&body(indent), true).unwrap_err().to_string();
            assert!(err.contains(expected), "{indent}: {err}");
        }
    }
}
