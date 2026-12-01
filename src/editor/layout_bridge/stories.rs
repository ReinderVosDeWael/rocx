//! Raw guards for header and footer stories in sectioned layout.

use std::collections::BTreeSet;

use super::{
    Children, IGNORABLE, Profile, ResolvedParagraphSizes, attrs, content, paragraph, resolve_sizes,
};
use crate::{
    Diagnostic, HeaderFooterType, Result, Rule,
    editor::{ImportedDocument, ImportedStory, SectionStoryKind},
    ooxml::WordParts,
    xml::Node,
};

pub(super) fn reference_kind(prop: &Node) -> Option<SectionStoryKind> {
    match prop.name.as_str() {
        "w:headerReference" => Some(SectionStoryKind::Header),
        "w:footerReference" => Some(SectionStoryKind::Footer),
        _ => None,
    }
}

pub(super) fn verify_reference_shape(
    reference: &Node,
    profile: Profile,
) -> std::result::Result<HeaderFooterType, String> {
    attrs(reference, &["w:type", "r:id"])?;
    content(reference, Children::Empty)?;
    let variant = match reference.get("w:type") {
        Some("default") => HeaderFooterType::Default,
        Some("first") if profile.allows_story_variants() => HeaderFooterType::First,
        Some("even") if profile.allows_story_variants() => HeaderFooterType::Even,
        _ if profile.allows_story_variants() => {
            return Err(format!(
                "{} requires w:type default, first, or even",
                reference.name
            ));
        }
        _ => return Err(format!("only default {} is supported", reference.name)),
    };
    if reference.get("r:id").is_none_or(str::is_empty) {
        return Err(format!("{} requires a nonempty r:id", reference.name));
    }
    Ok(variant)
}

/// Verify relationship IDs from the already guarded direct section properties.
pub(super) fn verify_references(doc: &ImportedDocument, body: &Node) -> Result<()> {
    let mut checked = BTreeSet::new();
    let mut header_ids = None;
    let mut footer_ids = None;
    for (index, props) in body
        .elements()
        .filter_map(|block| match block.name.as_str() {
            "w:sectPr" => Some(block),
            "w:p" => block.child("w:pPr")?.child("w:sectPr"),
            _ => None,
        })
        .enumerate()
    {
        for reference in props.elements() {
            let Some(kind) = reference_kind(reference) else {
                continue;
            };
            let id = reference
                .get("r:id")
                .expect("guarded by verify_reference_shape");
            if !checked.insert((kind, id)) {
                continue;
            }
            let name = kind.as_str();
            let location = format!("section {index}");
            let ids = match kind {
                SectionStoryKind::Header => &mut header_ids,
                SectionStoryKind::Footer => &mut footer_ids,
            };
            let ids = match ids {
                Some(ids) => ids,
                None => ids.insert(
                    doc.package
                        .relationships(&doc.main, name)?
                        .into_iter()
                        .map(|(id, _)| id)
                        .collect::<BTreeSet<_>>(),
                ),
            };
            if !ids.contains(id) {
                return Err(unsupported(
                    &location,
                    format!("expected a {name} relationship for {id:?}"),
                )
                .into());
            }
            let (_, part) = doc
                .package
                .related(&doc.main, &format!("#{id}"))?
                .ok_or_else(|| {
                    unsupported(&location, format!("missing {name} target for {id:?}"))
                })?;
            story_part(doc, &part, kind)?;
        }
    }
    Ok(())
}

fn story_part(doc: &ImportedDocument, part: &str, kind: SectionStoryKind) -> Result<Node> {
    let (name, mime, expected_root) = match kind {
        SectionStoryKind::Header => (
            "header",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml",
            "w:hdr",
        ),
        SectionStoryKind::Footer => (
            "footer",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml",
            "w:ftr",
        ),
    };
    if doc.package.content_type_for(part)?.as_deref() != Some(mime) {
        return Err(unsupported(part, format!("incorrect {name} part content type")).into());
    }
    let root = doc.package.word(part)?;
    if root.name != expected_root {
        return Err(unsupported(
            part,
            format!("expected {expected_root}, found {}", root.name),
        )
        .into());
    }
    Ok(root)
}

/// Verify a caller-selected physical header/footer part from this document's
/// [`ImportedDocument::stories`] and resolve one paragraph/run size per direct
/// block/run. The caller uses the document profile guard for eligible slots and
/// the typed story view for selection, text and ownership.
pub fn resolve_story_font_sizes(
    doc: &ImportedDocument,
    story: &ImportedStory,
    baseline: i32,
) -> Result<Vec<ResolvedParagraphSizes>> {
    let part = &story.part_name;
    let root = story_part(doc, part, story.kind)?;
    attrs(&root, &[IGNORABLE])
        .and_then(|()| content(&root, Children::Elements))
        .map_err(|message| unsupported(part, message))?;
    for (index, block) in root.elements().enumerate() {
        let location = format!("{part} block {index}");
        if block.name != "w:p" {
            return Err(unsupported(&location, format!("unsupported {}", block.name)).into());
        }
        paragraph(block, Profile::StoryFontSizes)
            .map_err(|message| unsupported(&location, message))?;
    }
    resolve_sizes(doc, &root, baseline)
}

fn unsupported(location: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Rule::UnsupportedProfile, message).at(location)
}
