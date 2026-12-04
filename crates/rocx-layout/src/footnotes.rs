//! Keep footnote paint separate from the editable body geometry.
use std::sync::Arc;

use rocx::{NoteNumberFormat, editor::layout_bridge::ResolvedFootnote};
use serde::Serialize;

use crate::{
    FlowStyle, LayoutSession, Line, PageSpec, ParagraphSize, PhysicalSnapshot, Row, StoryGeometry,
};

/// A page-local footnote and its separately painted trailing body marker.
#[derive(Clone, Debug, Serialize)]
pub struct FootnoteGeometry {
    pub paragraph: usize,
    pub source_id: String,
    /// Numeric counter in body reference order, regardless of painted format.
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
        let size = ParagraphSize::uniform;
        let label = match note.format {
            NoteNumberFormat::Decimal => note.number.to_string(),
            NoteNumberFormat::UpperRoman | NoteNumberFormat::LowerRoman => {
                crate::list_labels::roman_text(
                    note.number,
                    note.format == NoteNumberFormat::LowerRoman,
                )
                .ok_or("Roman footnote counters must be in 1–3999")?
            }
            _ => return Err("unsupported footnote number format".into()),
        };
        let marker_gap = (body_size / 12).max(1);
        // Validate both advances and ink at the actual trailing x origin.
        // The guarded reference paragraph has no alignment shift or indent.
        let marker_left = spec
            .left
            .checked_add(body.width)
            .and_then(|x| x.checked_add(marker_gap))
            .filter(|&x| i64::from(x) + i64::from(spec.right) < i64::from(spec.width))
            .ok_or("footnote marker does not fit the body row")?;
        let (marker, _) = self
            .layout_story_band(
                std::slice::from_ref(&label),
                &style,
                &[size(marker_size)],
                PageSpec {
                    left: marker_left,
                    ..spec
                },
                false,
            )
            .map_err(|error| format!("footnote marker does not fit the body row: {error}"))?;
        let marker = Arc::clone(&marker.paragraphs[0]);
        if marker.len() != 1 {
            return Err("footnote marker does not fit the body row".into());
        }
        let mut text = note.paragraphs.clone();
        text.first_mut()
            .ok_or("footnote must contain a paragraph")?
            .insert_str(0, &label);
        let styles = vec![FlowStyle::default(); text.len()];
        let sizes = vec![size(self.size); text.len()];
        let (layout, rows) = self.layout_story_band(&text, &styles, &sizes, spec, true)?;
        let reserve = rows.last().unwrap().bottom - rows[0].top;
        // A small gap separates body text and the unadorned note band.
        let reserve = reserve
            .checked_add(128)
            .ok_or("footnote reservation overflows")?;
        Ok(PreparedFootnote {
            paragraph: note.body_index,
            reserve,
            source_id: note.source_id.clone(),
            number: note.number as usize,
            marker,
            marker_gap,
            story: StoryGeometry {
                list_labels: Arc::from([]),
                glyph_colors: Arc::from([]),
                links: Arc::from([]),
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
