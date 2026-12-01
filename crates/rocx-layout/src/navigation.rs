//! Visual caret navigation for the horizontal left-to-right profile.
use serde::Serialize;
use std::sync::Arc;

use crate::{Affinity, PhysicalSnapshot, Row, TextPoint, nearest_caret};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaretMove {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    LineEnd,
}

/// Snapshot-local caret and the target x to retain on successive vertical moves.
#[derive(Clone, Debug, Serialize)]
pub struct VisualPosition {
    pub point: TextPoint,
    pub affinity: Affinity,
    pub preferred_x: Option<i32>,
    #[serde(skip)]
    owner: Arc<()>,
}

impl PhysicalSnapshot {
    pub(crate) fn next_text_page(&self, page: usize, forward: bool) -> Option<usize> {
        match (&self.text_pages, forward) {
            (Some(pages), true) => pages.get(pages.partition_point(|&p| p <= page)).copied(),
            (Some(pages), false) => pages
                .partition_point(|&p| p < page)
                .checked_sub(1)
                .map(|index| pages[index]),
            (None, true) => (page + 1 < self.rows.len()).then_some(page + 1),
            (None, false) => page.checked_sub(1),
        }
    }

    pub(crate) fn owns_position(&self, position: &VisualPosition) -> bool {
        Arc::ptr_eq(&position.owner, &self.owner)
    }

    fn adjacent_row(&self, page: usize, row: usize, forward: bool) -> Option<(usize, usize, &Row)> {
        let rows = self.rows.get(page)?;
        if forward {
            if let Some(r) = rows.get(row + 1) {
                Some((page, row + 1, r))
            } else {
                let page = self.next_text_page(page, true)?;
                Some((page, 0, self.rows[page].first()?))
            }
        } else if let Some(index) = row.checked_sub(1) {
            Some((page, index, rows.get(index)?))
        } else {
            let page = self.next_text_page(page, false)?;
            let rows = &self.rows[page];
            Some((page, rows.len().checked_sub(1)?, rows.last()?))
        }
    }

    fn at_row_stop(&self, row: &Row, offset: u32, preferred_x: Option<i32>) -> VisualPosition {
        let lines = &self.layout.paragraphs[row.paragraph];
        let affinity =
            if row.line > 0 && lines[row.line].start == offset && lines[row.line - 1].end == offset
            {
                Affinity::Downstream
            } else {
                Affinity::Upstream
            };
        VisualPosition {
            point: TextPoint {
                paragraph: row.paragraph,
                offset,
            },
            affinity,
            preferred_x,
            owner: Arc::clone(&self.owner),
        }
    }

    /// Bind caller-supplied scalar coordinates to this snapshot.
    pub fn visual_position(
        &self,
        point: TextPoint,
        affinity: Affinity,
        preferred_x: Option<i32>,
    ) -> Option<VisualPosition> {
        let caret = self.caret_box(point, affinity)?;
        Some(self.at_row_stop(&self.rows[caret.page][caret.row], point.offset, preferred_x))
    }

    /// Like `hit_test`, retaining which side of a soft wrap the user hit.
    pub fn hit_position(&self, page: usize, x: i32, y: i32) -> Option<VisualPosition> {
        let rows = self.rows.get(page)?;
        let indices = if let Some(Some(columns)) = self.column_sheets.get(page) {
            columns
                .hits
                .iter()
                .find(|band| band.left <= x && x < band.right)?
                .rows
                .clone()
        } else {
            0..rows.len()
        };
        let search = rows.get(indices.clone())?;
        let local = search.partition_point(|r| r.bottom <= y);
        let row = search.get(local)?;
        if y < row.top {
            return None;
        }
        let (_, offset) =
            self.layout
                .hit_row(page, indices.start + local, x.checked_sub(row.x)?)?;
        Some(self.at_row_stop(row, offset, None))
    }

    /// Move one visual stop or row. Left/right visit both visual sides of a
    /// soft wrap, and never stop inside a grapheme. Up/down preserve page-local
    /// preferred x across shorter lines and margins. At document edges a move
    /// past the available rows returns `None`.
    pub fn move_caret(
        &self,
        position: &VisualPosition,
        direction: CaretMove,
    ) -> Option<VisualPosition> {
        if !self.owns_position(position) {
            return None;
        }
        let current = self.caret_box(position.point, position.affinity)?;
        let row = &self.rows[current.page][current.row];
        let line = &self.layout.paragraphs[row.paragraph][row.line];
        let stops = &line.carets;
        match direction {
            CaretMove::LineStart => Some(self.at_row_stop(row, stops.first()?.offset, None)),
            CaretMove::LineEnd => Some(self.at_row_stop(row, stops.last()?.offset, None)),
            CaretMove::Left | CaretMove::Right => {
                let forward = direction == CaretMove::Right;
                let i = stops
                    .binary_search_by_key(&position.point.offset, |c| c.offset)
                    .ok()?;
                let stop = if forward {
                    stops.get(i + 1)
                } else {
                    i.checked_sub(1).and_then(|j| stops.get(j))
                };
                if let Some(stop) = stop {
                    return Some(self.at_row_stop(row, stop.offset, None));
                }
                let (_, _, next) = self.adjacent_row(current.page, current.row, forward)?;
                let stops = &self.layout.paragraphs[next.paragraph][next.line].carets;
                let next_stop = if forward {
                    stops.first()?
                } else {
                    stops.last()?
                };
                Some(self.at_row_stop(next, next_stop.offset, None))
            }
            CaretMove::Up | CaretMove::Down => {
                let (_, _, next) =
                    self.adjacent_row(current.page, current.row, direction == CaretMove::Down)?;
                let preferred = position.preferred_x.unwrap_or(current.x);
                let target = &self.layout.paragraphs[next.paragraph][next.line];
                let stop = nearest_caret(target, preferred.saturating_sub(next.x))?;
                Some(self.at_row_stop(next, stop.offset, Some(preferred)))
            }
        }
    }
}
