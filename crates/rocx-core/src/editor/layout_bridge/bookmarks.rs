//! Direct bookmark pairs in consecutive ordinary body paragraphs.

use std::collections::{BTreeMap, BTreeSet};

use super::{Check, Children, Node, attrs, content};
use crate::{BookmarkName, Diagnostic, Result, Rule, editor::resource_fields::unsigned_decimal};

/// A guarded bookmark in physical body and inline coordinates (excluding pPr).
#[derive(Debug)]
pub struct ResolvedBodyBookmark {
    pub body_index: usize,
    pub start_inline: usize,
    pub end_body_index: usize,
    pub end_inline: usize,
    pub name: String,
}

pub(super) fn is_marker(node: &Node) -> bool {
    matches!(node.name.as_str(), "w:bookmarkStart" | "w:bookmarkEnd")
}

pub(super) fn verify_shape(marker: &Node) -> Check {
    let start = marker.name == "w:bookmarkStart";
    attrs(
        marker,
        if start {
            &["w:id", "w:name"]
        } else {
            &["w:id"]
        },
    )?;
    content(marker, Children::Empty)?;
    if marker.get("w:id").and_then(unsigned_decimal).is_none() {
        return Err("bookmark requires a nonnegative decimal w:id".into());
    }
    if start {
        BookmarkName::new(marker.get("w:name").unwrap_or_default())
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub(super) fn collect(body: &Node) -> Result<Vec<ResolvedBodyBookmark>> {
    let mut ranges = Vec::new();
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut open = BTreeMap::new();
    for (body_index, paragraph) in body.elements().enumerate() {
        let at_paragraph = |message| {
            Diagnostic::new(Rule::UnsupportedProfile, message)
                .at(format!("body block {body_index}"))
        };
        if paragraph.name != "w:p" {
            if !open.is_empty() && paragraph.name != "w:sectPr" {
                return Err(
                    at_paragraph("bookmarks cannot cross non-paragraph body blocks").into(),
                );
            }
            continue;
        }
        let inlines = || paragraph.elements().filter(|node| node.name != "w:pPr");
        if open.is_empty() && !inlines().any(is_marker) {
            continue;
        }
        for (index, node) in inlines().enumerate() {
            let error = |message| {
                Diagnostic::new(Rule::UnsupportedProfile, message)
                    .at(format!("body block {body_index} inline {index}"))
            };
            if !is_marker(node) {
                if node.name != "w:r"
                    || !node
                        .elements()
                        .all(|item| matches!(item.name.as_str(), "w:rPr" | "w:t"))
                {
                    return Err(error("bookmark paragraphs require direct text runs").into());
                }
                continue;
            }
            let id = node
                .get("w:id")
                .and_then(unsigned_decimal)
                .expect("guarded bookmark ID");
            if node.name == "w:bookmarkStart" {
                let name = node.get("w:name").expect("guarded bookmark name");
                if ids.len() == 4096 {
                    return Err(error("too many bookmarks for this layout profile").into());
                }
                if !ids.insert(id) || !names.insert(name.to_ascii_lowercase()) {
                    return Err(error("duplicate bookmark ID or name in the main body").into());
                }
                open.insert(id, (body_index, index, name));
            } else {
                let Some((start_body, start_inline, name)) = open.remove(&id) else {
                    return Err(error(if open.is_empty() {
                        "bookmark end requires a preceding start"
                    } else {
                        "bookmark start and end IDs differ"
                    })
                    .into());
                };
                ranges.push(ResolvedBodyBookmark {
                    body_index: start_body,
                    start_inline,
                    end_body_index: body_index,
                    end_inline: index,
                    name: name.into(),
                });
            }
        }
        if !open.is_empty()
            && paragraph
                .child("w:pPr")
                .and_then(|p| p.child("w:sectPr"))
                .is_some()
        {
            return Err(at_paragraph("bookmarks cannot cross a section boundary").into());
        }
    }
    if let Some((body_index, start_inline, _)) = open.values().min() {
        return Err(Diagnostic::new(
            Rule::UnsupportedProfile,
            "bookmark start requires a matching end",
        )
        .at(format!("body block {body_index} inline {start_inline}"))
        .into());
    }
    ranges.sort_unstable_by_key(|range| (range.body_index, range.start_inline));
    Ok(ranges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        editor::layout_bridge::{Profile, paragraph},
        xml::W,
    };

    const START: &str = "<w:bookmarkStart w:id='7' w:name='Destination'/>";
    const END: &str = "<w:bookmarkEnd w:id='7'/>";
    const TEXT: &str = "<w:r><w:t>text</w:t></w:r>";

    fn body(markup: &str) -> Node {
        Node::parse(format!("<w:body xmlns:w='{W}'>{markup}</w:body>").as_bytes()).unwrap()
    }

    fn check(body: &Node) -> std::result::Result<Vec<ResolvedBodyBookmark>, String> {
        for node in body.elements().filter(|n| n.name == "w:p") {
            paragraph(node, Profile::SectionedTableFlow)?;
        }
        collect(body).map_err(|error| error.to_string())
    }

    #[test]
    fn validates_shapes_and_tracks_original_positions() {
        let body = body(&format!(
            "<w:tbl/><w:p><w:pPr/>{TEXT}{START}{TEXT}{END}\
             <w:bookmarkStart w:id='8' w:name='Next'/>{TEXT}<w:bookmarkEnd w:id='8'/></w:p>"
        ));
        let ranges = check(&body).unwrap();
        assert_eq!(ranges.len(), 2);
        assert_eq!(
            (
                ranges[0].body_index,
                ranges[0].start_inline,
                ranges[0].end_inline
            ),
            (1, 1, 3)
        );
        assert_eq!(
            (
                ranges[1].body_index,
                ranges[1].start_inline,
                ranges[1].end_inline
            ),
            (1, 4, 6)
        );
        let p = body.child("w:p").unwrap();
        for profile in [
            Profile::Plain,
            Profile::Direct,
            Profile::FontSizes,
            Profile::SectionedFontSizes,
            Profile::StoryFontSizes,
            Profile::CellFontSizes,
        ] {
            assert!(
                paragraph(p, profile)
                    .unwrap_err()
                    .contains("w:bookmarkStart")
            );
        }
    }

    #[test]
    fn rejects_ambiguous_or_unsupported_pairs_instead_of_ignoring_markers() {
        for (markup, expected) in [
            (
                format!("<w:p>{START}{TEXT}</w:p><w:tbl/><w:p>{END}</w:p>"),
                "non-paragraph body blocks",
            ),
            (
                format!("<w:p><w:pPr><w:sectPr/></w:pPr>{START}{TEXT}</w:p><w:p>{END}</w:p>"),
                "section boundary",
            ),
            (format!("<w:p>{END}{TEXT}{START}</w:p>"), "preceding start"),
            (
                format!("<w:p>{START}{TEXT}<w:bookmarkEnd w:id='8'/></w:p>"),
                "IDs differ",
            ),
            (
                format!("<w:p>{START}{TEXT}{END}</w:p><w:p>{START}{TEXT}{END}</w:p>"),
                "duplicate",
            ),
            (
                format!(
                    "<w:p>{START}{TEXT}{END}</w:p><w:p>\
                      <w:bookmarkStart w:id='8' w:name='destination'/>{TEXT}\
                      <w:bookmarkEnd w:id='8'/></w:p>"
                ),
                "duplicate",
            ),
            (
                format!("<w:p><w:bookmarkStart w:id='7' w:name='bad name'/>{TEXT}{END}</w:p>"),
                "invalid bookmark name",
            ),
            (
                format!(
                    "<w:p><w:bookmarkStart w:id='7' w:name='Destination' w:colFirst='0'/>{TEXT}{END}</w:p>"
                ),
                "colFirst",
            ),
            (
                format!("<w:p>{START}<w:r><w:br/></w:r>{END}</w:p>"),
                "direct text runs",
            ),
        ] {
            let err = check(&body(&markup)).unwrap_err();
            assert!(err.contains(expected), "{markup}: {err}");
        }
    }
}
