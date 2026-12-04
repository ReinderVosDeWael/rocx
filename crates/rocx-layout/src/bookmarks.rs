//! Source-mapped bookmark metadata, independent of pagination and paint.

use std::collections::BTreeMap;

use rocx::editor::layout_bridge::ResolvedBodyBookmark;
use serde::Serialize;

use crate::{Affinity, PhysicalSnapshot, TextPoint};

/// A bookmark range in original body coordinates. Scalars are measured
/// inside each endpoint paragraph; the start is inclusive and end exclusive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BookmarkRange {
    pub name: String,
    pub paragraph: usize,
    pub start: u32,
    pub end: u32,
    /// End paragraph when it differs from the start paragraph.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_paragraph: Option<usize>,
}

impl BookmarkRange {
    fn last_paragraph(&self) -> usize {
        self.end_paragraph.unwrap_or(self.paragraph)
    }
}

/// A direct body hyperlink's half-open scalar range and its resolved
/// bookmark in the same original body. This is metadata, not a URL
/// or a navigation action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BookmarkLink {
    pub paragraph: usize,
    pub start: u32,
    pub end: u32,
    pub target: BookmarkRange,
}

pub(crate) struct BookmarkLinkSpan {
    pub(crate) paragraph: usize,
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) name: String,
}

impl PhysicalSnapshot {
    /// Read-only bookmark metadata in body order. Other layout profiles return
    /// an empty slice. Use the range endpoints with the normal selection APIs.
    pub fn bookmarks(&self) -> &[BookmarkRange] {
        &self.bookmarks
    }

    /// Read-only same-document bookmark links in source body/inline order.
    /// Use normal selection and caret APIs with either set of endpoints.
    pub fn bookmark_links(&self) -> &[BookmarkLink] {
        &self.bookmark_links
    }

    fn check_bookmark_endpoint(
        &self,
        paragraph: usize,
        offset: u32,
        kind: &str,
    ) -> Result<(), String> {
        let point = TextPoint { paragraph, offset };
        if self.caret_box(point, Affinity::Upstream).is_none()
            || crate::glyph_colors::cuts_cluster(&self.layout.paragraphs[paragraph], offset)
        {
            return Err(format!(
                "body block {paragraph}: {kind} at scalar {offset} is not a shaped caret boundary"
            ));
        }
        Ok(())
    }

    pub(crate) fn set_bookmarks(&mut self, ranges: Vec<BookmarkRange>) -> Result<(), String> {
        for range in &ranges {
            self.check_bookmark_endpoint(range.paragraph, range.start, "bookmark")?;
            self.check_bookmark_endpoint(range.last_paragraph(), range.end, "bookmark")?;
        }
        self.bookmarks = ranges;
        Ok(())
    }

    pub(crate) fn set_bookmark_links(
        &mut self,
        spans: Vec<BookmarkLinkSpan>,
    ) -> Result<(), String> {
        if spans.is_empty() {
            return Ok(());
        }
        let by_name: BTreeMap<_, _> = self
            .bookmarks
            .iter()
            .map(|range| (range.name.as_str(), range))
            .collect();
        self.bookmark_links = spans
            .into_iter()
            .map(|span| {
                let target = by_name.get(span.name.as_str()).ok_or(BOOKMARK_MISMATCH)?;
                for offset in [span.start, span.end] {
                    self.check_bookmark_endpoint(span.paragraph, offset, "bookmark hyperlink")?;
                }
                Ok(BookmarkLink {
                    paragraph: span.paragraph,
                    start: span.start,
                    end: span.end,
                    target: (*target).clone(),
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(())
    }

    pub(crate) fn has_bookmark(&self, paragraph: usize) -> bool {
        self.bookmarks
            .iter()
            .take_while(|range| range.paragraph <= paragraph)
            .any(|range| paragraph <= range.last_paragraph())
    }

    pub(crate) fn has_bookmark_link(&self, paragraph: usize) -> bool {
        self.bookmark_links
            .binary_search_by_key(&paragraph, |link| link.paragraph)
            .is_ok()
    }
}

pub(crate) struct BookmarkProjection {
    checked: Vec<ResolvedBodyBookmark>,
    pending: BTreeMap<(usize, usize), (usize, bool)>,
    offsets: Vec<[Option<u32>; 2]>,
}

pub(crate) const BOOKMARK_MISMATCH: &str = "raw and typed bookmark projections differ";

impl BookmarkProjection {
    pub(crate) fn new(checked: Vec<ResolvedBodyBookmark>) -> Self {
        let pending = checked
            .iter()
            .enumerate()
            .flat_map(|(index, range)| {
                [
                    ((range.body_index, range.start_inline), (index, true)),
                    ((range.end_body_index, range.end_inline), (index, false)),
                ]
            })
            .collect();
        let offsets = vec![[None; 2]; checked.len()];
        Self {
            checked,
            pending,
            offsets,
        }
    }

    pub(crate) fn expects_marker(&self, paragraph: usize, index: usize) -> bool {
        self.pending.contains_key(&(paragraph, index))
    }

    pub(crate) fn paragraph_has_markers(&self, paragraph: usize) -> bool {
        self.pending
            .range((paragraph, 0)..=(paragraph, usize::MAX))
            .next()
            .is_some()
    }

    pub(crate) fn marker(
        &mut self,
        paragraph: usize,
        index: usize,
        name: &str,
        offset: u32,
    ) -> Result<(), String> {
        let key = (paragraph, index);
        let &(range, start) = self.pending.get(&key).ok_or(BOOKMARK_MISMATCH)?;
        let expected = if start {
            "w:bookmarkStart"
        } else {
            "w:bookmarkEnd"
        };
        if name != expected || (!start && self.offsets[range][0].is_none()) {
            return Err(BOOKMARK_MISMATCH.into());
        }
        self.offsets[range][usize::from(!start)] = Some(offset);
        self.pending.remove(&key);
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<Vec<BookmarkRange>, String> {
        if !self.pending.is_empty() {
            return Err(BOOKMARK_MISMATCH.into());
        }
        self.checked
            .into_iter()
            .zip(self.offsets)
            .map(|(range, [start, end])| {
                Ok(BookmarkRange {
                    name: range.name,
                    paragraph: range.body_index,
                    start: start.ok_or(BOOKMARK_MISMATCH)?,
                    end: end.ok_or(BOOKMARK_MISMATCH)?,
                    end_paragraph: (range.end_body_index != range.body_index)
                        .then_some(range.end_body_index),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matched_point_bookmark_projects_equal_endpoints() {
        let checked = vec![ResolvedBodyBookmark {
            body_index: 0,
            start_inline: 0,
            end_body_index: 0,
            end_inline: 1,
            name: "Point".into(),
        }];
        let mut projection = BookmarkProjection::new(checked);
        assert!(projection.marker(0, 0, "w:bookmarkEnd", 0).is_err());
        projection.marker(0, 0, "w:bookmarkStart", 0).unwrap();
        projection.marker(0, 1, "w:bookmarkEnd", 0).unwrap();
        let ranges = projection.finish().unwrap();
        assert_eq!(
            ranges,
            [BookmarkRange {
                name: "Point".into(),
                paragraph: 0,
                start: 0,
                end: 0,
                end_paragraph: None,
            }]
        );
    }

    #[test]
    fn cross_paragraph_bookmarks_protect_interior_paragraphs() {
        let font = include_bytes!("../tests/fonts/DejaVuSans-subset.ttf");
        let mut session = crate::LayoutSession::new(font.to_vec(), 768).unwrap();
        let mut page = session
            .layout_pages(
                &["A".into(), "B".into(), "C".into(), "D".into(), "E".into()],
                crate::PageSpec {
                    width: 4096,
                    height: 4096,
                    left: 0,
                    right: 0,
                    top: 0,
                    bottom: 0,
                    space_before: 0,
                    space_after: 0,
                },
            )
            .unwrap();
        page.set_bookmarks(vec![BookmarkRange {
            name: "Span".into(),
            paragraph: 1,
            start: 0,
            end: 1,
            end_paragraph: Some(3),
        }])
        .unwrap();
        assert_eq!(
            (0..5).map(|i| page.has_bookmark(i)).collect::<Vec<_>>(),
            [false, true, true, true, false]
        );
    }

    #[test]
    fn endpoints_cannot_split_a_shaped_cluster() {
        let font = include_bytes!("../tests/fonts/DejaVuSans-subset.ttf");
        let mut session = crate::LayoutSession::new(font.to_vec(), 768).unwrap();
        let mut page = session
            .layout_pages(
                &["office".into()],
                crate::PageSpec {
                    width: 4096,
                    height: 2048,
                    left: 0,
                    right: 0,
                    top: 0,
                    bottom: 0,
                    space_before: 0,
                    space_after: 0,
                },
            )
            .unwrap();
        let range = |end| BookmarkRange {
            name: "Ligature".into(),
            paragraph: 0,
            start: 1,
            end,
            end_paragraph: None,
        };
        assert!(
            page.set_bookmarks(vec![range(2)])
                .unwrap_err()
                .contains("shaped caret boundary")
        );
        assert!(page.bookmarks().is_empty());
        page.set_bookmarks(vec![range(4)]).unwrap();
        assert_eq!(page.bookmarks(), &[range(4)]);
    }
}
