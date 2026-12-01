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
    /// Default decimal number, in body reference order.
    pub number: usize,
    pub marker: Arc<Vec<Line>>,
    pub marker_x: i32,
    pub marker_baseline: i32,
    pub story: StoryGeometry,
}

pub(crate) struct PreparedFootnote {
    pub paragraph: usize,
    pub reserve: i32,
    source_id: String,
    number: usize,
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
        number: usize,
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
        let (marker, _) = self.layout_story_band(
            &[number.to_string()],
            &style,
            &sizes(marker_size),
            spec,
            false,
        )?;
        let marker = Arc::clone(&marker.paragraphs[0]);
        if marker.len() != 1 {
            return Err("footnote marker must fit on one row".into());
        }
        let marker_gap = (body_size / 12).max(1);
        let available = i64::from(spec.width) - i64::from(spec.left) - i64::from(spec.right);
        if i64::from(body.width) + i64::from(marker_gap) + i64::from(marker[0].width) > available {
            return Err("footnote marker does not fit the body row".into());
        }
        let (layout, rows) = self.layout_story_band(
            &[format!("{number}{}", note.text)],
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
            number,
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
    fn paint(mut self, row: &Row, line: &Line, shift: i32) -> FootnoteGeometry {
        if shift != 0 {
            for row in Arc::make_mut(&mut self.story.rows) {
                row.top -= shift;
                row.baseline -= shift;
                row.bottom -= shift;
            }
        }
        FootnoteGeometry {
            paragraph: self.paragraph,
            source_id: self.source_id,
            number: self.number,
            marker: self.marker,
            marker_x: row.x + line.width + self.marker_gap,
            marker_baseline: row.baseline - (row.baseline - row.top) / 4,
            story: self.story,
        }
    }
}

pub(crate) fn place(
    prepared: Vec<PreparedFootnote>,
    pages: &[Arc<Vec<Row>>],
    lines: &[Arc<Vec<Line>>],
) -> Vec<Vec<FootnoteGeometry>> {
    if prepared.is_empty() {
        return Vec::new();
    }
    let mut next = prepared.into_iter().peekable();
    let output = pages
        .iter()
        .map(|rows| {
            let stack: Vec<_> = rows
                .iter()
                .filter_map(|row| {
                    next.next_if(|note| note.paragraph == row.paragraph)
                        .map(|note| (row, note))
                })
                .collect();
            let mut shift = 0;
            let mut painted: Vec<_> = stack
                .into_iter()
                .rev()
                .map(|(row, note)| {
                    let reserve = note.reserve;
                    let placed = note.paint(row, &lines[row.paragraph][row.line], shift);
                    shift += reserve;
                    placed
                })
                .collect();
            painted.reverse();
            painted
        })
        .collect();
    debug_assert!(next.next().is_none());
    output
}

impl PhysicalSnapshot {
    /// The first footnote on this physical sheet, if any.
    pub fn page_footnote(&self, page: usize) -> Option<&FootnoteGeometry> {
        self.page_footnotes(page)?.first()
    }

    /// Footnote paint in body reference order, outside body text selection.
    /// An existing sheet without notes returns an empty slice.
    pub fn page_footnotes(&self, page: usize) -> Option<&[FootnoteGeometry]> {
        self.rows.get(page)?;
        Some(self.footnotes.get(page).map_or(&[], Vec::as_slice))
    }

    pub(crate) fn has_footnote_reference(&self, paragraph: usize) -> bool {
        self.footnotes
            .iter()
            .flatten()
            .any(|note| note.paragraph == paragraph)
    }
}
