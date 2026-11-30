//! Color-only data stays out of shape, wrap, and physical placement keys.
use std::sync::Arc;

use serde::Serialize;

use crate::{Line, PhysicalSnapshot, Row};

#[derive(Clone, Copy)]
pub(crate) struct ColorSpan {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) rgb: [u8; 3],
}

/// A direct color applied to a half-open range of glyphs in a page-local body row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct GlyphColorSpan {
    pub row: usize,
    pub start: usize,
    pub end: usize,
    pub rgb: [u8; 3],
}

pub(crate) fn validate(
    paragraphs: &[Arc<Vec<Line>>],
    colors: &[Vec<ColorSpan>],
) -> Result<(), String> {
    if colors.is_empty() {
        return Ok(());
    }
    if paragraphs.len() != colors.len() {
        return Err("color and paragraph projections differ".into());
    }
    for (paragraph, (lines, spans)) in paragraphs.iter().zip(colors).enumerate() {
        let mut end = 0;
        for span in spans {
            if span.start < end
                || span.end <= span.start
                || lines.last().is_none_or(|line| line.end < span.end)
            {
                return Err(format!(
                    "body block {paragraph}: invalid direct color range"
                ));
            }
            end = span.end;
            for offset in [span.start, span.end] {
                if cuts_cluster(lines, offset) {
                    return Err(format!(
                        "body block {paragraph}: direct color at scalar {offset} cuts a shaped cluster"
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn cuts_cluster(lines: &[Line], offset: u32) -> bool {
    let index = lines.partition_point(|line| line.end <= offset);
    lines.get(index).is_some_and(|line| {
        offset > line.start
            && line
                .glyphs
                .binary_search_by_key(&offset, |glyph| glyph.cluster)
                .is_err()
    })
}

pub(crate) fn paint(
    pages: &[Arc<Vec<Row>>],
    paragraphs: &[Arc<Vec<Line>>],
    colors: &[Vec<ColorSpan>],
) -> Vec<Vec<GlyphColorSpan>> {
    if colors.iter().all(Vec::is_empty) {
        return Vec::new();
    }
    pages
        .iter()
        .map(|rows| {
            let mut result: Vec<GlyphColorSpan> = Vec::new();
            for (row_index, row) in rows.iter().enumerate() {
                let spans = &colors[row.paragraph];
                if spans.is_empty() {
                    continue;
                }
                let line = &paragraphs[row.paragraph][row.line];
                let index = spans.partition_point(|span| span.end <= line.start);
                let mut spans = spans[index..].iter().peekable();
                for (glyph_index, glyph) in line.glyphs.iter().enumerate() {
                    while spans.peek().is_some_and(|span| span.end <= glyph.cluster) {
                        spans.next();
                    }
                    let Some(span) = spans.peek() else { break };
                    if glyph.cluster < span.start {
                        continue;
                    }
                    match result.last_mut() {
                        Some(last)
                            if last.row == row_index
                                && last.end == glyph_index
                                && last.rgb == span.rgb =>
                        {
                            last.end += 1;
                        }
                        _ => result.push(GlyphColorSpan {
                            row: row_index,
                            start: glyph_index,
                            end: glyph_index + 1,
                            rgb: span.rgb,
                        }),
                    }
                }
            }
            result
        })
        .collect()
}

impl PhysicalSnapshot {
    /// Color overrides for the existing body glyph stream, or `None` for a missing page.
    pub fn page_glyph_colors(&self, page: usize) -> Option<&[GlyphColorSpan]> {
        self.rows.get(page)?;
        Some(self.glyph_colors.get(page).map_or(&[], Vec::as_slice))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FlowStyle, LayoutSession, PageSpec, ParagraphSize, SectionPages};

    #[test]
    fn recoloring_reuses_placement_and_cluster_cuts_do_not_reset_it() {
        let input = ["office".to_string()];
        let sections = [SectionPages::next(
            1,
            PageSpec {
                width: 4096,
                height: 2048,
                left: 0,
                right: 0,
                top: 0,
                bottom: 0,
                space_before: 0,
                space_after: 0,
            },
        )];
        let styles = [FlowStyle::default()];
        let sizes = [ParagraphSize {
            default: 768,
            spans: Vec::new(),
        }];
        let face = include_bytes!("../tests/fonts/DejaVuSans-subset.ttf");
        let mut session = LayoutSession::new(face.to_vec(), 768).unwrap();
        let mut colors = [vec![ColorSpan {
            start: 1,
            end: 4,
            rgb: [100, 150, 50],
        }]];
        let layout = |session: &mut LayoutSession, colors: &[Vec<ColorSpan>]| {
            session.layout_sectioned_painted_pages(
                &input,
                &sections,
                &styles,
                &sizes,
                &[],
                crate::hyperlinks::BodyPaint {
                    colors,
                    ..Default::default()
                },
            )
        };
        let first = layout(&mut session, &colors).unwrap();
        assert_eq!(
            first.page_glyph_colors(0).unwrap(),
            [GlyphColorSpan {
                row: 0,
                start: 1,
                end: 2,
                rgb: [100, 150, 50],
            }]
        );
        colors[0][0].end = 2;
        assert!(
            layout(&mut session, &colors)
                .unwrap_err()
                .contains("cuts a shaped cluster")
        );
        colors[0][0].end = 4;
        colors[0][0].rgb = [60, 20, 90];
        let changed = layout(&mut session, &colors).unwrap();
        assert_eq!(changed.layout.reuse.page_hits, 1);
        assert_eq!(changed.layout.reuse.line_hits, 1);
        assert!(Arc::ptr_eq(&first.rows[0], &changed.rows[0]));
        assert_eq!(changed.page_glyph_colors(0).unwrap()[0].rgb, [60, 20, 90]);
        assert_eq!(first.page_glyph_colors(0).unwrap()[0].rgb, [100, 150, 50]);
    }
}
