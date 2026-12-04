//! Comment anchors and stories are metadata, never page ink or body hits.

use std::collections::BTreeMap;

use rocx::editor::layout_bridge::ResolvedCommentRange;
use serde::Serialize;

use crate::PhysicalSnapshot;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CommentRun {
    pub text: String,
    pub bold: bool,
}

/// A read-only comment story attached to a half-open body scalar range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CommentRange {
    pub id: u32,
    pub part_name: String,
    pub paragraph: usize,
    pub start: u32,
    /// Omitted from serialized local ranges.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_paragraph: Option<usize>,
    pub end: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initials: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub paragraphs: Vec<Vec<CommentRun>>,
}

impl PhysicalSnapshot {
    /// Comment ranges in start-marker order. Other profiles return an empty slice.
    pub fn comment_ranges(&self) -> &[CommentRange] {
        &self.comment_ranges
    }

    pub(crate) fn set_comment_ranges(&mut self, ranges: Vec<CommentRange>) -> Result<(), String> {
        for range in &ranges {
            let end_paragraph = range.end_paragraph.unwrap_or(range.paragraph);
            if (range.paragraph, range.start) >= (end_paragraph, range.end) {
                return Err(format!(
                    "body block {}: comment range is empty",
                    range.paragraph
                ));
            }
            self.check_range_endpoint(range.paragraph, range.start, "comment start")?;
            self.check_range_endpoint(end_paragraph, range.end, "comment end")?;
        }
        self.comment_ranges = ranges;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommentMarker {
    Start,
    End,
    Reference,
}

pub(crate) const COMMENT_MISMATCH: &str = "raw and typed comment projections differ";

pub(crate) struct CommentProjection {
    raw: Vec<ResolvedCommentRange>,
    offsets: Vec<[Option<u32>; 2]>,
    pending: BTreeMap<(usize, usize), (usize, CommentMarker)>,
}

impl CommentProjection {
    pub(crate) fn new(raw: Vec<ResolvedCommentRange>) -> Self {
        use CommentMarker::*;
        let pending = raw
            .iter()
            .enumerate()
            .flat_map(|(index, range)| {
                [
                    ((range.body_index, range.start_inline), (index, Start)),
                    ((range.end_body_index, range.end_inline), (index, End)),
                    (
                        (range.end_body_index, range.reference_inline),
                        (index, Reference),
                    ),
                ]
            })
            .collect();
        let offsets = vec![[None; 2]; raw.len()];
        Self {
            raw,
            offsets,
            pending,
        }
    }

    pub(crate) fn consume(
        &mut self,
        paragraph: usize,
        inline: usize,
        offset: u32,
    ) -> Option<CommentMarker> {
        let (index, marker) = self.pending.remove(&(paragraph, inline))?;
        match marker {
            CommentMarker::Start => self.offsets[index][0] = Some(offset),
            CommentMarker::End => self.offsets[index][1] = Some(offset),
            CommentMarker::Reference => {}
        }
        Some(marker)
    }

    pub(crate) fn finish(self) -> Result<Vec<CommentRange>, String> {
        if !self.pending.is_empty() {
            return Err(COMMENT_MISMATCH.into());
        }
        self.raw
            .into_iter()
            .zip(self.offsets)
            .map(|(raw, [start, end])| {
                Ok(CommentRange {
                    id: raw.id,
                    part_name: raw.part_name,
                    paragraph: raw.body_index,
                    start: start.ok_or(COMMENT_MISMATCH)?,
                    end_paragraph: (raw.body_index != raw.end_body_index)
                        .then_some(raw.end_body_index),
                    end: end.ok_or(COMMENT_MISMATCH)?,
                    author: raw.author,
                    initials: raw.initials,
                    date: raw.date,
                    paragraphs: raw
                        .paragraphs
                        .into_iter()
                        .map(|paragraph| {
                            paragraph
                                .into_iter()
                                .map(|run| CommentRun {
                                    text: run.text,
                                    bold: run.bold,
                                })
                                .collect()
                        })
                        .collect(),
                })
            })
            .collect()
    }
}
