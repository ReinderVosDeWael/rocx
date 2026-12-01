//! Source-mapped bookmark metadata, independent of pagination and paint.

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

impl PhysicalSnapshot {
    /// Read-only bookmark metadata in body order. Other layout profiles return
    /// an empty slice. Use the range endpoints with the normal selection APIs.
    pub fn bookmarks(&self) -> &[BookmarkRange] {
        &self.bookmarks
    }

    pub(crate) fn set_bookmarks(&mut self, ranges: Vec<BookmarkRange>) -> Result<(), String> {
        for range in &ranges {
            let lines = &self.layout.paragraphs[range.paragraph];
            for offset in [range.start, range.end] {
                let point = TextPoint {
                    paragraph: range.paragraph,
                    offset,
                };
                if self.caret_box(point, Affinity::Upstream).is_none()
                    || crate::glyph_colors::cuts_cluster(lines, offset)
                {
                    return Err(format!(
                        "body block {}: bookmark at scalar {offset} is not a shaped caret boundary",
                        range.paragraph
                    ));
                }
            }
        }
        self.bookmarks = ranges;
        Ok(())
    }

    pub(crate) fn has_bookmark(&self, paragraph: usize) -> bool {
        self.bookmarks
            .binary_search_by_key(&paragraph, |range| range.paragraph)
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
