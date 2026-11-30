//! Direct, solid run underlines. Decoration does not affect text geometry.
use std::sync::Arc;

use rustybuzz::Face;
use serde::Serialize;

use crate::{Line, PhysicalSnapshot, glyph_colors::cuts_cluster};

pub(crate) struct UnderlineSpan {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) size: i32,
    pub(crate) rgb: Option<[u8; 3]>,
}

/// A solid underline segment in page-local 1/64 point coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct UnderlineSegment {
    pub paragraph: usize,
    pub start: u32,
    pub end: u32,
    pub left: i32,
    pub right: i32,
    pub top: i64,
    pub thickness: i64,
    /// `None` uses the renderer's ordinary text color.
    pub rgb: Option<[u8; 3]>,
}

pub(crate) struct UnderlineMetrics {
    position: i64,
    thickness: i64,
    em: i64,
}

pub(crate) fn validate(
    font: &[u8],
    paragraphs: &[Arc<Vec<Line>>],
    underlines: &[Vec<UnderlineSpan>],
) -> Result<Option<UnderlineMetrics>, String> {
    if underlines.iter().all(Vec::is_empty) {
        return Ok(None);
    }
    if paragraphs.len() != underlines.len() {
        return Err("underline and paragraph projections differ".into());
    }
    for (paragraph, (lines, spans)) in paragraphs.iter().zip(underlines).enumerate() {
        let mut end = 0;
        for span in spans {
            if span.start < end
                || span.end <= span.start
                || lines.last().is_none_or(|line| line.end < span.end)
            {
                return Err(format!(
                    "body block {paragraph}: invalid direct underline range"
                ));
            }
            end = span.end;
            for offset in [span.start, span.end] {
                if cuts_cluster(lines, offset) {
                    return Err(format!(
                        "body block {paragraph}: underline at scalar {offset} cuts a shaped cluster"
                    ));
                }
                let line = lines.get(lines.partition_point(|line| line.end < offset));
                if line.is_none_or(|line| {
                    line.carets
                        .binary_search_by_key(&offset, |caret| caret.offset)
                        .is_err()
                }) {
                    return Err(format!(
                        "body block {paragraph}: underline scalar {offset} is not a caret stop"
                    ));
                }
            }
        }
    }
    let face = Face::from_slice(font, 0).ok_or("invalid font face at index 0")?;
    let metrics = face
        .underline_metrics()
        .filter(|metrics| metrics.thickness > 0)
        .ok_or("the pinned face has no positive underline thickness")?;
    Ok(Some(UnderlineMetrics {
        position: i64::from(metrics.position),
        thickness: i64::from(metrics.thickness),
        em: i64::from(face.units_per_em()),
    }))
}

pub(crate) fn paint(
    snapshot: &PhysicalSnapshot,
    underlines: &[Vec<UnderlineSpan>],
    metrics: UnderlineMetrics,
) -> Vec<Vec<UnderlineSegment>> {
    let scale = |units: i64, size: i32| {
        let scaled = units * i64::from(size);
        scaled.signum() * ((scaled.abs() + metrics.em / 2) / metrics.em)
    };
    snapshot
        .rows
        .iter()
        .map(|rows| {
            let mut segments = Vec::new();
            for row in rows.iter() {
                let line = &snapshot.layout.paragraphs[row.paragraph][row.line];
                let spans = &underlines[row.paragraph];
                let first = spans.partition_point(|span| span.end <= line.start);
                let x = |offset| {
                    line.carets
                        .binary_search_by_key(&offset, |caret| caret.offset)
                        .ok()
                        .and_then(|index| row.x.checked_add(line.carets[index].x))
                };
                for span in spans[first..]
                    .iter()
                    .take_while(|span| span.start < line.end)
                {
                    let start = span.start.max(line.start);
                    let end = span.end.min(line.end);
                    let (Some(left), Some(right)) = (x(start), x(end)) else {
                        continue;
                    };
                    if right > left {
                        segments.push(UnderlineSegment {
                            paragraph: row.paragraph,
                            start,
                            end,
                            left,
                            right,
                            top: i64::from(row.baseline) - scale(metrics.position, span.size),
                            thickness: scale(metrics.thickness, span.size).max(1),
                            rgb: span.rgb,
                        });
                    }
                }
            }
            segments
        })
        .collect()
}

impl PhysicalSnapshot {
    /// Standalone decoration paint for an existing physical sheet.
    pub fn page_underlines(&self, page: usize) -> Option<&[UnderlineSegment]> {
        self.rows.get(page)?;
        Some(self.underlines.get(page).map_or(&[], Vec::as_slice))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LayoutSession;

    #[test]
    fn refuse_decoration_ending_inside_a_ligature() {
        let font = include_bytes!("../tests/fonts/DejaVuSans-subset.ttf");
        let layout = LayoutSession::new(font.to_vec(), 768)
            .unwrap()
            .layout(&["office".to_string()], 4096, 1)
            .unwrap();
        let spans = [vec![UnderlineSpan {
            start: 1,
            end: 2,
            size: 768,
            rgb: None,
        }]];
        let Err(error) = validate(font, &layout.paragraphs, &spans) else {
            panic!("underline cut the ffi cluster");
        };
        assert!(error.contains("cuts a shaped cluster"));
    }
}
