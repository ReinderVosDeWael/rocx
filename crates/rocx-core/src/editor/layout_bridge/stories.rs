//! Raw guards for header and footer stories in sectioned layout.

use std::collections::BTreeSet;

use super::{
    Children, IGNORABLE, Profile, ResolvedParagraphSizes, ResolvedParagraphSpacing, attrs, content,
    direct_faces, hyperlinks, paragraph, resolve_sizes, size_resolver,
    stored_fields::{self, ResolvedStoredInline},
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
    for (index, props) in super::direct_section_properties(body).enumerate() {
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

/// Physical alignment of a direct header/footer paragraph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoryAlignment {
    #[default]
    Left,
    Center,
    Right,
}

pub(super) fn alignment(prop: &Node) -> std::result::Result<StoryAlignment, String> {
    match prop.get("w:val") {
        Some("left") => Ok(StoryAlignment::Left),
        Some("center") => Ok(StoryAlignment::Center),
        Some("right") => Ok(StoryAlignment::Right),
        _ => Err("expected explicit left, center, or right story alignment".into()),
    }
}

/// Layout properties of one direct paragraph in a physical story part.
#[derive(Debug, PartialEq, Eq)]
pub struct ResolvedStoryParagraph {
    pub alignment: StoryAlignment,
    pub numbering: Option<super::DirectListSpec>,
    pub sizes: ResolvedParagraphSizes,
    pub spacing: Option<ResolvedParagraphSpacing>,
    /// Raw direct face declarations for the named-face profile's typed join.
    pub run_fonts: Option<Vec<Option<String>>>,
    /// The primary face must also match the exact theme family in its bytes.
    pub theme_face: bool,
    /// Guarded read-only simple metadata caches, indexed in the story paragraph.
    pub stored_inlines: Vec<ResolvedStoredInline>,
    /// Direct text links resolved against this physical story's relationships.
    pub hyperlinks: Vec<hyperlinks::ResolvedBodyHyperlink>,
}

/// Resolve only the sizes from the guarded header/footer paragraph projection.
pub fn resolve_story_font_sizes(
    doc: &ImportedDocument,
    story: &ImportedStory,
    baseline: i32,
) -> Result<Vec<ResolvedParagraphSizes>> {
    Ok(
        resolve_paragraphs(doc, story, baseline, Profile::StoryFontSizes, None, false)?
            .into_iter()
            .map(|paragraph| paragraph.sizes)
            .collect(),
    )
}

/// Verify and project the caller-selected physical part from this document's
/// [`ImportedDocument::stories`]. Use the document profile guard to check
/// eligible slots and the typed story view for selection, text and ownership.
/// Direct RGB runs are guarded here; callers must paint them from the typed
/// runs and reject any color boundary that cuts a shaped cluster.
pub fn resolve_story_paragraphs(
    doc: &ImportedDocument,
    story: &ImportedStory,
    baseline: i32,
) -> Result<Vec<ResolvedStoryParagraph>> {
    resolve_paragraphs(doc, story, baseline, Profile::StoryPaint, None, false)
}

/// Resolve a physical story using the named-face section cascade, but require
/// its effective face (including empty paragraphs) to be the named primary.
/// Shaping, line metrics and both story painters use that same primary face.
pub fn resolve_primary_face_story_paragraphs(
    doc: &ImportedDocument,
    story: &ImportedStory,
    baseline: i32,
    primary_name: &str,
) -> Result<Vec<ResolvedStoryParagraph>> {
    resolve_paragraphs(
        doc,
        story,
        baseline,
        Profile::StoryPrimaryFace,
        Some(primary_name),
        false,
    )
}

/// Resolve inherited spacing only for the pinned profile's top-anchored header.
pub fn resolve_pinned_header_paragraphs(
    doc: &ImportedDocument,
    story: &ImportedStory,
    baseline: i32,
    primary_name: &str,
) -> Result<Vec<ResolvedStoryParagraph>> {
    if story.kind != SectionStoryKind::Header {
        return Err(
            unsupported(&story.part_name, "pinned header spacing requires a header").into(),
        );
    }
    resolve_paragraphs(
        doc,
        story,
        baseline,
        Profile::StoryPrimaryFace,
        Some(primary_name),
        true,
    )
}

fn resolve_paragraphs(
    doc: &ImportedDocument,
    story: &ImportedStory,
    baseline: i32,
    profile: Profile,
    primary_name: Option<&str>,
    inherited_header_spacing: bool,
) -> Result<Vec<ResolvedStoryParagraph>> {
    let part = &story.part_name;
    let root = story_part(doc, part, story.kind)?;
    attrs(&root, &[IGNORABLE])
        .and_then(|()| content(&root, Children::Elements))
        .map_err(|message| unsupported(part, message))?;
    let mut alignments = Vec::new();
    let mut run_count = 0;
    let mut has_links = false;
    for (index, block) in root.elements().enumerate() {
        let location = format!("{part} block {index}");
        if block.name != "w:p" {
            return Err(unsupported(&location, format!("unsupported {}", block.name)).into());
        }
        if matches!(profile, Profile::StoryPaint) {
            for inline in block.elements().filter(|node| node.name != "w:pPr") {
                if inline.name == "w:hyperlink" {
                    has_links = true;
                }
                run_count += if matches!(inline.name.as_str(), "w:fldSimple" | "w:hyperlink") {
                    inline.elements().count().max(1)
                } else {
                    1
                };
                if run_count > 512 {
                    return Err(unsupported(&location, "too many story runs").into());
                }
            }
        }
        paragraph(block, profile).map_err(|message| unsupported(&location, message))?;
        let align = block
            .child("w:pPr")
            .and_then(|props| props.child("w:jc"))
            .map(alignment)
            .transpose()
            .map_err(|message| unsupported(&location, message))?
            .unwrap_or_default();
        alignments.push(align);
    }
    if let Some(primary_name) = primary_name {
        let styles = doc.style_part()?;
        let styles = styles.as_ref().map(|(_, root)| root);
        let mut resolver = size_resolver(doc, styles, baseline, Profile::SectionedDirectFontFaces)?;
        resolver.verify_default_character_style(styles)?;
        let theme = super::theme::MinorLatin::new(doc, part);
        return root
            .elements()
            .zip(alignments)
            .enumerate()
            .map(|(index, (block, alignment))| {
                let location = format!("{part} block {index}");
                let resolved = direct_faces::resolve_paragraph(
                    &mut resolver,
                    block,
                    &location,
                    primary_name,
                    profile,
                    &theme,
                    inherited_header_spacing,
                )?;
                if let Some(face) = resolved.face {
                    return Err(unsupported(
                        &location,
                        format!("story requires primary font {primary_name:?}, found {face:?}"),
                    )
                    .into());
                }
                Ok(ResolvedStoryParagraph {
                    alignment,
                    numbering: None,
                    sizes: resolved.sizes,
                    spacing: resolved.spacing,
                    run_fonts: Some(resolved.run_fonts),
                    theme_face: resolved.theme_face,
                    stored_inlines: Vec::new(),
                    hyperlinks: Vec::new(),
                })
            })
            .collect();
    }
    let sizes = resolve_sizes(doc, &root, baseline, has_links)?;
    if sizes.len() != alignments.len() {
        return Err(unsupported(part, "story paragraph and size projections differ").into());
    }
    let stored = if matches!(profile, Profile::StoryPaint) {
        stored_fields::collect(&root)
    } else {
        (0..alignments.len()).map(|_| Vec::new()).collect()
    };
    let hyperlinks = if has_links {
        hyperlinks::resolve_story(doc, part, &root)?
    } else {
        (0..alignments.len()).map(|_| Vec::new()).collect()
    };
    let mut requests = Vec::new();
    for (index, paragraph) in root.elements().enumerate() {
        let location = format!("{part} block {index}");
        let reference = if paragraph
            .child("w:pPr")
            .and_then(|props| props.child("w:numPr"))
            .is_some()
        {
            if !paragraph
                .elements()
                .all(|node| matches!(node.name.as_str(), "w:pPr" | "w:r"))
            {
                return Err(
                    unsupported(&location, "numbered stories require ordinary text runs").into(),
                );
            }
            Some(
                super::numbering::direct_reference(paragraph)
                    .map_err(|message| unsupported(&location, message))?,
            )
        } else {
            None
        };
        requests.push((paragraph, reference, location));
    }
    let numbers = if requests.iter().any(|(_, reference, _)| reference.is_some()) {
        let specs = super::numbering::resolve_list_specs(doc, requests)?;
        if specs.iter().flatten().any(|spec| {
            spec.level != 0
                || spec.format != super::ListLabelFormat::Decimal
                || spec.template != super::ListLabelTemplate::CurrentDot
                || spec.first_row_gutter
        }) {
            return Err(unsupported(
                part,
                "expected level-0 decimal story numbers with an explicit hanging tab",
            )
            .into());
        }
        specs
    } else {
        vec![None; alignments.len()]
    };
    Ok(alignments
        .into_iter()
        .zip(sizes)
        .zip(stored)
        .zip(hyperlinks)
        .zip(numbers)
        .map(
            |((((alignment, sizes), stored_inlines), hyperlinks), numbering)| {
                ResolvedStoryParagraph {
                    alignment,
                    numbering,
                    sizes,
                    spacing: None,
                    run_fonts: None,
                    theme_face: false,
                    stored_inlines,
                    hyperlinks,
                }
            },
        )
        .collect())
}

fn unsupported(location: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Rule::UnsupportedProfile, message).at(location)
}
