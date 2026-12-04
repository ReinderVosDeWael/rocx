//! Read-only source-mapped link annotations, separate from positioning.
use std::sync::Arc;

use serde::Serialize;

use crate::{Line, PhysicalSnapshot, SelectionRect, TextPoint, glyph_colors::ColorSpan};

pub(crate) struct LinkSpan {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) target: Arc<str>,
}

#[derive(Default)]
pub(crate) struct BodyPaint<'a> {
    pub(crate) colors: &'a [Vec<ColorSpan>],
    pub(crate) links: &'a [Vec<LinkSpan>],
    pub(crate) underlines: &'a [Vec<crate::underlines::UnderlineSpan>],
}

/// One visual portion of an external hyperlink. The scalar range describes the
/// entire source link; the rectangle describes only this physical row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LinkRegion {
    pub paragraph: usize,
    pub start: u32,
    pub end: u32,
    pub target: Arc<str>,
    pub rect: SelectionRect,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PageLinks {
    pages: Vec<Vec<LinkRegion>>,
    paragraphs: Vec<usize>,
}

pub(crate) fn validate(
    paragraphs: &[Arc<Vec<Line>>],
    links: &[Vec<LinkSpan>],
    location: &str,
) -> Result<(), String> {
    if links.is_empty() {
        return Ok(());
    }
    if paragraphs.len() != links.len() {
        return Err("hyperlink and paragraph projections differ".into());
    }
    let mut total = 0;
    for (paragraph, (lines, spans)) in paragraphs.iter().zip(links).enumerate() {
        total += spans.len();
        if total > 4096 {
            return Err("too many hyperlinks for this layout profile".into());
        }
        let mut end = 0;
        for span in spans {
            if span.start < end || span.end <= span.start {
                return Err(format!(
                    "{location} {paragraph}: invalid direct hyperlink range"
                ));
            }
            end = span.end;
            for offset in [span.start, span.end] {
                let line = lines.get(lines.partition_point(|line| line.end < offset));
                if line.is_none_or(|line| {
                    line.carets
                        .binary_search_by_key(&offset, |caret| caret.offset)
                        .is_err()
                }) {
                    return Err(format!(
                        "{location} {paragraph}: hyperlink scalar {offset} is not a caret stop"
                    ));
                }
                if crate::glyph_colors::cuts_cluster(lines, offset) {
                    return Err(format!(
                        "{location} {paragraph}: hyperlink at scalar {offset} cuts a shaped cluster"
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn paint(snapshot: &PhysicalSnapshot, links: &[Vec<LinkSpan>]) -> PageLinks {
    if links.iter().all(Vec::is_empty) {
        return PageLinks::default();
    }
    let mut pages = vec![Vec::new(); snapshot.rows.len()];
    let mut paragraphs = Vec::new();
    for (paragraph, spans) in links
        .iter()
        .enumerate()
        .filter(|(_, spans)| !spans.is_empty())
    {
        paragraphs.push(paragraph);
        let point = |offset| TextPoint { paragraph, offset };
        for span in spans {
            let rects = snapshot
                .selection_rects(point(span.start), point(span.end))
                .expect("validated hyperlink ranges have scalar stops");
            for rect in rects {
                pages[rect.page].push(LinkRegion {
                    paragraph,
                    start: span.start,
                    end: span.end,
                    target: Arc::clone(&span.target),
                    rect,
                });
            }
        }
    }
    PageLinks { pages, paragraphs }
}

impl PhysicalSnapshot {
    /// External link annotations for one physical sheet. Querying does not follow their targets.
    pub fn page_links(&self, page: usize) -> Option<&[LinkRegion]> {
        self.rows.get(page)?;
        Some(self.links.pages.get(page).map_or(&[], Vec::as_slice))
    }

    pub(crate) fn has_hyperlink(&self, paragraph: usize) -> bool {
        self.links.paragraphs.binary_search(&paragraph).is_ok()
    }
}
