//! Generated line-number ink, composed only after physical pagination.
use serde::Serialize;

use crate::{Glyph, LayoutSession, PhysicalSnapshot, Row, Widths, text};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Restart {
    Page,
    Section,
    Continuous,
}

pub(crate) struct SectionLineNumbering {
    pub start: u32,
    pub count_by: u32,
    pub distance: i32,
    pub restart: Restart,
}

pub(crate) struct LineNumbering {
    pub sections: Vec<SectionLineNumbering>,
    /// Sorted body indices of suppressed paragraphs and structural closers.
    pub uncounted_rows: Vec<usize>,
}

/// Generated decimal gutter ink aligned to a body row, not an edit target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LineNumberLabel {
    /// Zero-based body block ordinal of the numbered row.
    pub paragraph: usize,
    pub number: u32,
    pub text: String,
    /// Page-local origin and advance in 1/64 point.
    pub x: i32,
    pub advance: i32,
    pub baseline: i32,
    /// Primary-face glyphs relative to `x` and `baseline`; clusters are local to `text`.
    pub glyphs: Vec<Glyph>,
}

impl PhysicalSnapshot {
    /// Read-only line-number ink for an existing sheet, empty if unpainted.
    pub fn page_line_numbers(&self, page: usize) -> Option<&[LineNumberLabel]> {
        self.rows.get(page)?;
        Some(self.line_numbers.get(page).map_or(&[], Vec::as_slice))
    }
}

#[derive(Default)]
struct Counter {
    section: Option<usize>,
    value: u32,
}

impl Counter {
    fn begin_page(&mut self, section: usize, settings: &SectionLineNumbering) {
        if self.section != Some(section) {
            if self.section.is_none()
                || settings.restart != Restart::Continuous
                || settings.start > 0
            {
                self.value = settings.start;
            }
            self.section = Some(section);
        } else if settings.restart == Restart::Page {
            self.value = 0;
        }
    }

    fn count(&mut self, step: u32) -> Result<Option<u32>, String> {
        self.value = self
            .value
            .checked_add(1)
            .ok_or("line-number counter overflow")?;
        Ok(self.value.is_multiple_of(step).then_some(self.value))
    }
}

impl LayoutSession {
    pub(crate) fn place_line_numbers(
        &self,
        snapshot: &mut PhysicalSnapshot,
        numbering: &LineNumbering,
    ) -> Result<(), String> {
        let face = rustybuzz::Face::from_slice(&self.font, 0).expect("validated session font");
        let mut counter = Counter::default();
        let mut pages = Vec::with_capacity(snapshot.rows.len());
        for (page, rows) in snapshot.rows.iter().enumerate() {
            let metrics = snapshot
                .page_metrics(page)
                .ok_or("missing line-number page metrics")?;
            let settings = numbering
                .sections
                .get(metrics.section)
                .ok_or("missing line-number settings")?;
            let edge = metrics.spec.left - settings.distance;
            if edge <= 0 {
                return Err(format!(
                    "section {}: line-number distance leaves no gutter",
                    metrics.section
                ));
            }
            counter.begin_page(metrics.section, settings);
            let mut labels = Vec::new();
            for row in rows.iter() {
                let context = |error| format!("body block {}: {error}", row.paragraph);
                if snapshot.layout.paragraphs[row.paragraph].len() != 1 {
                    return Err(context("line numbering does not support soft wrapping"));
                }
                if numbering
                    .uncounted_rows
                    .binary_search(&row.paragraph)
                    .is_ok()
                {
                    continue;
                }
                let Some(number) = counter.count(settings.count_by)? else {
                    continue;
                };
                let text = number.to_string();
                let shaped = text::shape_sized(&text, &self.font, self.size, &[])?;
                let mut lines = text::wrap_widths(
                    &shaped,
                    Widths {
                        first: edge,
                        rest: edge,
                    },
                )?;
                let [line] = lines.as_mut_slice() else {
                    return Err(context("line number does not fit in the gutter"));
                };
                let x = edge - line.width;
                if x < 0 || !ink_fits(&face, &line.glyphs, row, x, edge) {
                    return Err(context("line number does not fit in the gutter"));
                }
                labels.push(LineNumberLabel {
                    paragraph: row.paragraph,
                    number,
                    text,
                    x,
                    advance: line.width,
                    baseline: row.baseline,
                    glyphs: std::mem::take(&mut line.glyphs),
                });
            }
            pages.push(labels);
        }
        snapshot.line_numbers = pages;
        Ok(())
    }
}

fn ink_fits(face: &rustybuzz::Face<'_>, glyphs: &[Glyph], row: &Row, x: i32, edge: i32) -> bool {
    let em = i64::from(face.units_per_em());
    !glyphs.is_empty()
        && glyphs.iter().all(|glyph| {
            glyph.id != 0
                && face
                    .glyph_bounding_box(rustybuzz::ttf_parser::GlyphId(glyph.id as u16))
                    .is_some_and(|bounds| {
                        let x = (i64::from(x) + i64::from(glyph.x)) * em;
                        let y = (i64::from(row.baseline) + i64::from(glyph.y)) * em;
                        let size = i64::from(glyph.font_size);
                        x + i64::from(bounds.x_min) * size >= 0
                            && x + i64::from(bounds.x_max) * size <= i64::from(edge) * em
                            && y - i64::from(bounds.y_max) * size >= i64::from(row.top) * em
                            && y - i64::from(bounds.y_min) * size <= i64::from(row.bottom) * em
                    })
        })
}
