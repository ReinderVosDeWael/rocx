//! Default header/footer paint geometry, separate from body editing and flow.
use std::{collections::BTreeMap, sync::Arc};

use rocx::{
    HeaderFooterType,
    editor::{
        ImportedDocument, ImportedStory, ImportedStoryBlock,
        layout_bridge::resolve_story_font_sizes,
    },
};
use serde::Serialize;

use crate::{
    FlowStyle, LayoutSession, LayoutSnapshot, PageSpec, ParagraphSize, PhysicalSnapshot, Row,
    SectionPages,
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
}

#[derive(Clone, Default, Debug)]
pub(crate) struct PageStories {
    header: Option<StoryGeometry>,
    footer: Option<StoryGeometry>,
}

#[derive(Clone, Copy)]
pub(crate) struct StoryMargins {
    pub header: Option<i32>,
    pub footer: Option<i32>,
}

impl PhysicalSnapshot {
    /// Return a read-only story from the page's effective section.
    pub fn page_story(&self, page: usize, kind: StoryKind) -> Option<&StoryGeometry> {
        let stories = self.stories.get(self.page_metrics(page)?.section)?;
        match kind {
            StoryKind::Header => stories.header.as_ref(),
            StoryKind::Footer => stories.footer.as_ref(),
        }
    }
}

struct StoryContent {
    text: Vec<String>,
    styles: Vec<FlowStyle>,
    sizes: Vec<ParagraphSize>,
}

impl LayoutSession {
    pub(crate) fn prepare_page_stories(
        &mut self,
        doc: &ImportedDocument,
        sections: &[SectionPages],
        distances: &[StoryMargins],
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
        let mut output = vec![PageStories::default(); sections.len()];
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
            if story.variant != HeaderFooterType::Default {
                return Err(location("only default stories are supported".into()));
            }
            let page = sections
                .get(story.section_index)
                .ok_or("unknown story section")?
                .spec;
            let distance = distances
                .get(story.section_index)
                .ok_or("missing story distances")?;
            let band = story_band(page, *distance, kind).map_err(location)?;
            let geometry = if let Some((_, _, reused)) =
                placements.iter().find(|(k, spec, existing)| {
                    *k == kind && *spec == band && existing.part_name.as_ref() == part
                }) {
                StoryGeometry {
                    inherited: story.inherited,
                    ..reused.clone()
                }
            } else {
                let key = (kind, part);
                if !contents.contains_key(&key) {
                    if contents.len() >= 32 {
                        return Err(location("too many physical story parts".into()));
                    }
                    contents.insert(key, project_story(doc, story, self.size).map_err(location)?);
                }
                let content = &contents[&key];
                let (layout, rows) = self
                    .layout_story_band(
                        &content.text,
                        &content.styles,
                        &content.sizes,
                        band,
                        kind == StoryKind::Footer,
                    )
                    .map_err(location)?;
                let geometry = StoryGeometry {
                    part_name: Arc::from(part),
                    inherited: story.inherited,
                    layout,
                    rows,
                };
                placements.push((kind, band, geometry.clone()));
                geometry
            };
            let section = &mut output[story.section_index];
            let slot = match kind {
                StoryKind::Header => &mut section.header,
                StoryKind::Footer => &mut section.footer,
            };
            if slot.replace(geometry).is_some() {
                return Err(location("ambiguous effective story".into()));
            }
        }
        Ok(output)
    }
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
) -> Result<StoryContent, String> {
    if story.blocks.len() > 64 {
        return Err("too many story blocks".into());
    }
    let resolved =
        resolve_story_font_sizes(doc, story, baseline).map_err(|error| error.to_string())?;
    if resolved.len() != story.blocks.len() {
        return Err("story size and block projections differ".into());
    }
    let mut text = Vec::new();
    let mut sizes = Vec::new();
    let mut byte_count = 0;
    let mut run_count = 0;
    for (index, (block, metrics)) in story.blocks.iter().zip(&resolved).enumerate() {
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
        let (projected, size) = crate::import::project_runs(inlines, Some(metrics))
            .map_err(|error| format!("story block {index}: {error}"))?;
        byte_count += projected.len();
        if byte_count > 16 * 1024 {
            return Err("story text exceeds 16 KiB".into());
        }
        text.push(projected);
        sizes.push(size.ok_or("missing resolved story size")?);
    }
    let styles = vec![FlowStyle::default(); text.len()];
    Ok(StoryContent {
        text,
        styles,
        sizes,
    })
}
