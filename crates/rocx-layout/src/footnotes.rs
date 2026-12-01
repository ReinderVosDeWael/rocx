//! Keep footnote paint separate from the editable body geometry.
use std::sync::Arc;

use rocx::editor::layout_bridge::ResolvedFootnote;
use serde::Serialize;

use crate::{
    FlowStyle, LayoutSession, Line, PageSpec, ParagraphSize, PhysicalSnapshot, Row, StoryGeometry,
};

/// A page-local footnote and its separately painted trailing body marker.
#[derive(Clone, Debug, Serialize)]
pub struct FootnoteGeometry {
    pub paragraph: usize,
    pub source_id: String,
    pub marker: Arc<Vec<Line>>,
    pub marker_x: i32,
    pub marker_baseline: i32,
    pub story: StoryGeometry,
}

pub(crate) struct PreparedFootnote {
    pub paragraph: usize,
    pub reserve: i32,
    source_id: String,
    marker: Arc<Vec<Line>>,
    marker_gap: i32,
    story: StoryGeometry,
}

impl LayoutSession {
    pub(crate) fn prepare_footnote(
        &mut self,
        note: &ResolvedFootnote,
        body: &[Line],
        mut spec: PageSpec,
        body_size: i32,
    ) -> Result<PreparedFootnote, String> {
        let [body] = body else {
            return Err("guarded footnote reference requires a single body row".into());
        };
        if body.end == body.start {
            return Err("guarded footnote reference requires a nonempty body row".into());
        }
        let style = [FlowStyle::default()];
        spec.space_before = 0;
        spec.space_after = 0;
        let marker_size = ((i64::from(body_size) * 2) / 3).max(1) as i32;
        let sizes = |default| {
            [ParagraphSize {
                default,
                spans: Vec::new(),
            }]
        };
        let (marker, _) =
            self.layout_story_band(&["1".into()], &style, &sizes(marker_size), spec, false)?;
        let marker = Arc::clone(&marker.paragraphs[0]);
        let marker_gap = (body_size / 12).max(1);
        let available = i64::from(spec.width) - i64::from(spec.left) - i64::from(spec.right);
        if i64::from(body.width) + i64::from(marker_gap) + i64::from(marker[0].width) > available {
            return Err("footnote marker does not fit the body row".into());
        }
        let (layout, rows) = self.layout_story_band(
            &[format!("1{}", note.text)],
            &style,
            &sizes(self.size),
            spec,
            true,
        )?;
        let reserve = rows.last().unwrap().bottom - rows[0].top;
        // A small gap separates body text and the unadorned note band.
        let reserve = reserve
            .checked_add(128)
            .ok_or("footnote reservation overflows")?;
        Ok(PreparedFootnote {
            paragraph: note.body_index,
            reserve,
            source_id: note.source_id.clone(),
            marker,
            marker_gap,
            story: StoryGeometry {
                part_name: Arc::from(note.part_name.as_str()),
                inherited: false,
                layout,
                rows,
            },
        })
    }
}

impl PreparedFootnote {
    pub(crate) fn paint(self, row: &Row, line: &Line) -> FootnoteGeometry {
        FootnoteGeometry {
            paragraph: self.paragraph,
            source_id: self.source_id,
            marker: self.marker,
            marker_x: row.x + line.width + self.marker_gap,
            marker_baseline: row.baseline - (row.baseline - row.top) / 4,
            story: self.story,
        }
    }
}

impl PhysicalSnapshot {
    /// The footnote on this physical sheet, outside body text selection.
    pub fn page_footnote(&self, page: usize) -> Option<&FootnoteGeometry> {
        self.footnote
            .as_ref()
            .filter(|(index, _)| *index == page)
            .map(|(_, note)| note)
    }
}
