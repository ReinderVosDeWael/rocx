//! Selected header/footer paint geometry, separate from body editing and flow.
use std::{collections::BTreeMap, sync::Arc};

use rocx::{
    HeaderFooterType,
    editor::{
        ImportedDocument, ImportedStory, ImportedStoryBlock,
        layout_bridge::{
            DirectListSpec, StoryAlignment, resolve_pinned_header_paragraphs,
            resolve_primary_face_story_paragraphs, resolve_story_paragraphs,
        },
    },
};
use serde::Serialize;

use crate::{
    FlowAlign, FlowStyle, LayoutSession, LayoutSnapshot, PageSpec, ParagraphSize, PhysicalSnapshot,
    Row, SectionPages,
    glyph_colors::{self, ColorSpan, GlyphColorSpan},
    hyperlinks::{self, LinkSpan},
    list_labels::{ListLabel, place_resolved_labels},
};

pub use rocx::editor::SectionStoryKind as StoryKind;

/// Story-local paragraph/line indices with page-local physical coordinates.
/// Stories are paint layers and are not part of body hit testing or selection.
#[derive(Clone, Debug, Serialize)]
pub struct StoryGeometry {
    pub part_name: Arc<str>,
    pub inherited: bool,
    pub layout: LayoutSnapshot,
    pub rows: Arc<Vec<Row>>,
    /// Color overrides indexed by these story-local rows, not by body rows.
    pub glyph_colors: Arc<[GlyphColorSpan]>,
    /// Read-only regions for owner-local external links; not body hits.
    pub links: Arc<[StoryLinkRegion]>,
    /// Generated label paint in this story's paragraph coordinates.
    #[serde(skip_serializing_if = "<[ListLabel]>::is_empty")]
    pub list_labels: Arc<[ListLabel]>,
}

/// One visual portion of a link, in reusable page-local story coordinates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StoryLinkRegion {
    pub paragraph: usize,
    pub start: u32,
    pub end: u32,
    pub target: Arc<str>,
    pub row: usize,
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
}

#[derive(Clone, Default, Debug)]
pub(crate) struct PageStories {
    slots: [Option<StoryGeometry>; 6],
    title_page: bool,
    even_pages: bool,
}

impl PageStories {
    pub(crate) fn has_margin_story(&self) -> bool {
        self.slots.iter().any(Option::is_some)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct StoryMargins {
    pub header: Option<i32>,
    pub footer: Option<i32>,
    pub title_page: bool,
}

fn story_slot(kind: StoryKind, variant: HeaderFooterType) -> usize {
    let variant = match variant {
        HeaderFooterType::Default => 0,
        HeaderFooterType::First => 1,
        HeaderFooterType::Even => 2,
    };
    variant * 2 + usize::from(kind == StoryKind::Footer)
}

impl PhysicalSnapshot {
    /// Return a read-only story from the page's effective section.
    pub fn page_story(&self, page: usize, kind: StoryKind) -> Option<&StoryGeometry> {
        if self.is_parity_blank(page)? {
            return None;
        }
        let section = self.page_metrics(page)?.section;
        let stories = self.stories.get(section)?;
        let first = page
            .checked_sub(1)
            .and_then(|previous| self.page_metrics(previous))
            .is_none_or(|previous| previous.section != section);
        let variant = if first && stories.title_page {
            HeaderFooterType::First
        } else if stories.even_pages && page % 2 == 1 {
            HeaderFooterType::Even
        } else {
            HeaderFooterType::Default
        };
        stories.slots[story_slot(kind, variant)].as_ref()
    }
}

struct StoryContent {
    text: Vec<String>,
    styles: Vec<FlowStyle>,
    sizes: Vec<ParagraphSize>,
    colors: Vec<Vec<ColorSpan>>,
    links: Vec<Vec<LinkSpan>>,
    numbering: Vec<Option<DirectListSpec>>,
}

impl LayoutSession {
    pub(crate) fn prepare_page_stories(
        &mut self,
        doc: &ImportedDocument,
        sections: &[SectionPages],
        distances: &[StoryMargins],
        even_pages: bool,
        named_faces: bool,
    ) -> Result<Vec<PageStories>, String> {
        let stories = doc.stories().map_err(|error| error.to_string())?;
        if stories.is_empty() {
            return Ok(Vec::new());
        }
        // Bound projected and composed work independently of the package's
        // read limits. Geometry is stored once per section, not per sheet.
        if stories.len() > 256 {
            return Err("too many effective header/footer slots for this profile".into());
        }
        let mut contents = BTreeMap::new();
        let mut placements: Vec<(StoryKind, PageSpec, StoryGeometry)> = Vec::new();
        if sections.len() != distances.len() {
            return Err("story flags and section projections differ".into());
        }
        let mut output: Vec<_> = distances
            .iter()
            .map(|distance| PageStories {
                title_page: distance.title_page,
                even_pages,
                ..PageStories::default()
            })
            .collect();
        for story in &stories {
            let part = story.part_name.as_str();
            let kind = story.kind;
            let location = |error| {
                format!(
                    "section {} {} {part}: {error}",
                    story.section_index,
                    kind.as_str()
                )
            };
            let page = sections
                .get(story.section_index)
                .ok_or("unknown story section")?
                .spec;
            let distance = distances
                .get(story.section_index)
                .ok_or("missing story distances")?;
            let enabled = match story.variant {
                HeaderFooterType::Default => true,
                HeaderFooterType::First => distance.title_page,
                HeaderFooterType::Even => even_pages,
            };
            if !enabled && !named_faces {
                continue;
            }
            let band = enabled
                .then(|| story_band(page, *distance, kind))
                .transpose()
                .map_err(location)?;
            let key = (kind, part);
            if !contents.contains_key(&key) {
                if contents.len() >= 32 {
                    return Err(location("too many physical story parts".into()));
                }
                let primary = if named_faces {
                    if let Some((name, _)) = self.direct_font_names() {
                        Some((name, self.theme_verified_slots()[0]))
                    } else if self.weight_pair_bold.is_some() {
                        // The constructor verifies the exact Book subset; it
                        // cannot resolve a story requesting another family.
                        Some(("DejaVu Sans", true))
                    } else {
                        return Err(location("missing named story catalog".into()));
                    }
                } else {
                    None
                };
                let inherited_header_spacing = primary.is_some()
                    && self.weight_pair_bold.is_some()
                    && kind == StoryKind::Header;
                contents.insert(
                    key,
                    project_story(doc, story, self.size, primary, inherited_header_spacing)
                        .map_err(location)?,
                );
            }
            // Check named-face markup and face authority even for a stored
            // variant disabled in this section. Only enabled slots get geometry.
            let Some(band) = band else { continue };
            let geometry = if let Some((_, _, reused)) =
                placements.iter().find(|(k, spec, existing)| {
                    *k == kind && *spec == band && existing.part_name.as_ref() == part
                }) {
                StoryGeometry {
                    inherited: story.inherited,
                    ..reused.clone()
                }
            } else {
                let content = &contents[&key];
                let mut styles = content.styles.clone();
                let labels = self
                    .prepare_resolved_labels(
                        &content.numbering,
                        &mut styles,
                        &content.sizes,
                        "story",
                    )
                    .map_err(location)?;
                let (layout, rows) = self
                    .layout_story_band(
                        &content.text,
                        &styles,
                        &content.sizes,
                        band,
                        kind == StoryKind::Footer,
                    )
                    .map_err(location)?;
                glyph_colors::validate(&layout.paragraphs, &content.colors, "story block")
                    .map_err(location)?;
                let glyph_colors =
                    glyph_colors::paint_rows(&rows, &layout.paragraphs, &content.colors).into();
                let links = story_link_regions(&layout, &rows, &content.links).map_err(location)?;
                let list_labels = place_resolved_labels(&rows, &labels, self, band.width, "story")
                    .map_err(location)?
                    .into();
                let geometry = StoryGeometry {
                    part_name: Arc::from(part),
                    inherited: story.inherited,
                    layout,
                    rows,
                    glyph_colors,
                    links,
                    list_labels,
                };
                placements.push((kind, band, geometry.clone()));
                geometry
            };
            let section = &mut output[story.section_index];
            let slot = &mut section.slots[story_slot(kind, story.variant)];
            if slot.replace(geometry).is_some() {
                return Err(location("ambiguous effective story".into()));
            }
        }
        Ok(output)
    }
}

fn story_link_regions(
    layout: &LayoutSnapshot,
    rows: &[Row],
    links: &[Vec<LinkSpan>],
) -> Result<Arc<[StoryLinkRegion]>, String> {
    hyperlinks::validate(&layout.paragraphs, links, "story block")?;
    let mut regions = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let line = &layout.paragraphs[row.paragraph][row.line];
        for link in &links[row.paragraph] {
            let start = line.start.max(link.start);
            let end = line.end.min(link.end);
            if start >= end {
                continue;
            }
            let x = |offset| {
                let stop = line
                    .carets
                    .binary_search_by_key(&offset, |caret| caret.offset)
                    .ok()?;
                row.x.checked_add(line.carets[stop].x)
            };
            let left = x(start).ok_or("missing story link start coordinate")?;
            let right = x(end).ok_or("missing story link end coordinate")?;
            if left < right {
                regions.push(StoryLinkRegion {
                    paragraph: row.paragraph,
                    start: link.start,
                    end: link.end,
                    target: link.target.clone(),
                    row: index,
                    left,
                    right,
                    top: row.top,
                    bottom: row.bottom,
                });
            }
        }
    }
    Ok(regions.into())
}

fn story_band(page: PageSpec, margins: StoryMargins, kind: StoryKind) -> Result<PageSpec, String> {
    let (top, bottom) = match kind {
        StoryKind::Header => (
            margins.header.ok_or("expected explicit header distance")?,
            page.height - page.top,
        ),
        StoryKind::Footer => (
            page.height - page.bottom,
            margins.footer.ok_or("expected explicit footer distance")?,
        ),
    };
    if i64::from(top) + i64::from(bottom) >= i64::from(page.height) {
        return Err("story margin band has no available height".into());
    }
    Ok(PageSpec {
        top,
        bottom,
        ..page
    })
}

fn project_story(
    doc: &ImportedDocument,
    story: &ImportedStory,
    baseline: i32,
    primary: Option<(&str, bool)>,
    inherited_header_spacing: bool,
) -> Result<StoryContent, String> {
    if story.blocks.len() > 64 {
        return Err("too many story blocks".into());
    }
    let resolved = match primary {
        Some((name, _)) if inherited_header_spacing => {
            resolve_pinned_header_paragraphs(doc, story, baseline, name)
        }
        Some((name, _)) => resolve_primary_face_story_paragraphs(doc, story, baseline, name),
        None => resolve_story_paragraphs(doc, story, baseline),
    }
    .map_err(|error| error.to_string())?;
    if resolved.len() != story.blocks.len() {
        return Err("story paragraph and block projections differ".into());
    }
    let mut text = Vec::new();
    let mut styles = Vec::new();
    let mut sizes = Vec::new();
    let mut colors = Vec::new();
    let mut links = Vec::new();
    let mut numbering = Vec::new();
    let mut byte_count = 0;
    let mut run_count = 0;
    for (index, (block, paragraph)) in story.blocks.iter().zip(&resolved).enumerate() {
        if let Some((name, false)) = primary
            && paragraph.theme_face
        {
            return Err(format!(
                "story block {index}: supplied font bytes do not verify theme family {name:?}"
            ));
        }
        if !matches!(block, ImportedStoryBlock::Paragraph(_)) {
            return Err(format!("story block {index}: expected a paragraph"));
        }
        let inlines = story
            .inline_structure(index)
            .ok_or("missing story paragraph")?;
        run_count += inlines.len();
        if run_count > 512 {
            return Err("too many story runs".into());
        }
        let mut run_colors = Vec::new();
        let mut external = Vec::new();
        let (projected, size) = crate::import::project_runs_with_fonts(
            inlines,
            Some(&paragraph.sizes),
            Some(&mut run_colors),
            paragraph.run_fonts.as_deref(),
            &paragraph.stored_inlines,
            Some((&paragraph.hyperlinks, &mut external)),
        )
        .map_err(|error| format!("story block {index}: {error}"))?;
        byte_count += projected.len();
        if byte_count > 16 * 1024 {
            return Err("story text exceeds 16 KiB".into());
        }
        text.push(projected);
        let mut style = FlowStyle {
            align: match paragraph.alignment {
                StoryAlignment::Left => FlowAlign::Left,
                StoryAlignment::Center => FlowAlign::Center,
                StoryAlignment::Right => FlowAlign::Right,
            },
            ..FlowStyle::default()
        };
        if let Some(spacing) = paragraph.spacing {
            crate::import::apply_resolved_spacing(&mut style, spacing)
                .map_err(|error| format!("story block {index}: {error}"))?;
        }
        styles.push(style);
        sizes.push(size.ok_or("missing resolved story size")?);
        colors.push(run_colors);
        links.push(external);
        numbering.push(paragraph.numbering);
    }
    Ok(StoryContent {
        text,
        styles,
        sizes,
        colors,
        links,
        numbering,
    })
}
