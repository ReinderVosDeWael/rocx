//! Source-mapped bookmark metadata, independent of pagination and paint.

use std::collections::BTreeMap;

use rocx::editor::layout_bridge::ResolvedBodyBookmark;
use serde::Serialize;

use crate::{Affinity, PhysicalSnapshot, TextPoint};

/// A nonempty bookmark range in one original body paragraph, measured in
/// Unicode scalars. The start is inclusive; the end is exclusive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BookmarkRange {
    pub name: String,
    pub paragraph: usize,
    pub start: u32,
    pub end: u32,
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
            for offset in [range.start, range.end] {
                self.check_bookmark_endpoint(range.paragraph, offset, "bookmark")?;
            }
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
            .binary_search_by_key(&paragraph, |range| range.paragraph)
            .is_ok()
    }

    pub(crate) fn has_bookmark_link(&self, paragraph: usize) -> bool {
        self.bookmark_links
            .binary_search_by_key(&paragraph, |link| link.paragraph)
            .is_ok()
    }
}

pub(crate) struct BookmarkProjection<'a> {
    checked: &'a [ResolvedBodyBookmark],
    projected: &'a mut Vec<BookmarkRange>,
    start: Option<u32>,
}

pub(crate) const BOOKMARK_MISMATCH: &str = "raw and typed bookmark projections differ";

impl<'a> BookmarkProjection<'a> {
    pub(crate) fn new(
        checked: &'a [ResolvedBodyBookmark],
        projected: &'a mut Vec<BookmarkRange>,
    ) -> Self {
        Self {
            checked,
            projected,
            start: None,
        }
    }

    pub(crate) fn expects_marker(&self, index: usize) -> bool {
        self.checked
            .first()
            .is_some_and(|range| index == range.start_inline || index == range.end_inline)
    }

    pub(crate) fn marker(&mut self, index: usize, name: &str, offset: u32) -> Result<(), String> {
        let (range, rest) = self.checked.split_first().ok_or(BOOKMARK_MISMATCH)?;
        match (name, self.start) {
            ("w:bookmarkStart", None) if index == range.start_inline => {
                self.start = Some(offset);
            }
            ("w:bookmarkEnd", Some(start)) if index == range.end_inline => {
                if start == offset {
                    return Err("bookmark requires nonempty text".into());
                }
                self.projected.push(BookmarkRange {
                    name: range.name.clone(),
                    paragraph: range.body_index,
                    start,
                    end: offset,
                });
                self.checked = rest;
                self.start = None;
            }
            _ => return Err(BOOKMARK_MISMATCH.into()),
        }
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        if self.checked.is_empty() {
            Ok(())
        } else {
            Err(BOOKMARK_MISMATCH.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsed_and_mismatched_markers_do_not_project() {
        let checked = [ResolvedBodyBookmark {
            body_index: 0,
            start_inline: 0,
            end_inline: 1,
            name: "Point".into(),
        }];
        let mut ranges = Vec::new();
        let mut projection = BookmarkProjection::new(&checked, &mut ranges);
        assert!(projection.marker(0, "w:bookmarkEnd", 0).is_err());
        projection.marker(0, "w:bookmarkStart", 0).unwrap();
        assert_eq!(
            projection.marker(1, "w:bookmarkEnd", 0).unwrap_err(),
            "bookmark requires nonempty text"
        );
        assert!(projection.finish().is_err());
        assert!(ranges.is_empty());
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
