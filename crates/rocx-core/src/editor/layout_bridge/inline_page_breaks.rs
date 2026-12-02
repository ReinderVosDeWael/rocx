//! Guard standalone trailing page breaks in the sectioned body profiles.

use super::{Check, Children, Content, LayoutField, Node, attrs, content, layout, sectioned};
use crate::{Diagnostic, Result, Rule, editor::LayoutValue};

/// The main-story guard has already validated node shapes. In particular,
/// nested inline containers allow text only and cannot contain a page break.
pub(super) fn collect(body: &Node) -> Result<Vec<(usize, usize)>> {
    let mut breaks = Vec::new();
    let mut previous = None;
    let mut blocks = body.elements().enumerate().peekable();
    while let Some((body_index, block)) = blocks.next() {
        if block.name == "w:p"
            && let Some((inline_index, run)) = inlines(block).enumerate().find(|(_, node)| {
                node.name == "w:r"
                    && node.elements().any(|child| {
                        child.name == "w:br"
                            && !matches!(child.get("w:type"), None | Some("textWrapping"))
                    })
            })
        {
            let error = |message| {
                Diagnostic::new(Rule::UnsupportedProfile, message)
                    .at(format!("body block {body_index} inline {inline_index}"))
            };
            verify_break(run).map_err(error)?;
            if !ordinary_text(block, Some(inline_index))
                || !blocks
                    .peek()
                    .is_some_and(|(_, following)| ordinary_text(following, None))
            {
                return Err(error(
                    "inline page break requires a final standalone break run between ordinary nonempty text paragraphs in the same section"
                        .into(),
                )
                .into());
            }
            if previous.is_some_and(keeps_with_next) {
                return Err(error("inline page break cannot follow keep-with-next".into()).into());
            }
            breaks.push((body_index, inline_index));
        }
        previous = Some(block);
    }
    Ok(breaks)
}

fn verify_break(run: &Node) -> Check {
    let mut items = run.elements();
    let (Some(br), None) = (items.next(), items.next()) else {
        return Err("only a standalone w:br with w:type=\"page\" is supported".into());
    };
    if br.name != "w:br" || br.get("w:type") != Some("page") {
        return Err("only a standalone w:br with w:type=\"page\" is supported".into());
    }
    attrs(br, &["w:type"])?;
    content(br, Children::Empty)
}

fn inlines(paragraph: &Node) -> impl Iterator<Item = &Node> {
    paragraph.elements().filter(|node| node.name != "w:pPr")
}

fn ordinary_text(paragraph: &Node, break_index: Option<usize>) -> bool {
    if paragraph.name != "w:p"
        || paragraph.child("w:pPr").is_some_and(|props| {
            props.elements().any(|prop| {
                if prop.name == "w:bidi" {
                    return sectioned::on_off_switch(prop, "paragraph property") != Ok(false);
                }
                !matches!(
                    prop.name.as_str(),
                    "w:pStyle" | "w:rPr" | "w:jc" | "w:spacing" | "w:ind"
                )
            })
        })
    {
        return false;
    }

    let mut count = 0;
    for (index, run) in inlines(paragraph).enumerate() {
        if Some(index) != break_index {
            if break_index.is_some_and(|end| index > end) || !nonempty_text_run(run) {
                return false;
            }
            count += 1;
        }
    }
    count > 0
}

fn nonempty_text_run(run: &Node) -> bool {
    if run.name != "w:r" {
        return false;
    }
    let mut nonempty = false;
    for text in run.elements().filter(|item| item.name != "w:rPr") {
        if text.name != "w:t" {
            return false;
        }
        for child in &text.children {
            if let Content::Text(text) = child {
                if text.chars().any(char::is_control) {
                    return false;
                }
                nonempty |= !text.is_empty();
            }
        }
    }
    nonempty
}

fn keeps_with_next(block: &Node) -> bool {
    block.name == "w:p"
        && matches!(
            layout::inspect(block.child("w:pPr"), false).get(&LayoutField::KeepWithNext),
            Some(LayoutValue::Boolean(true))
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        editor::{
            ImportedDocument,
            layout_bridge::{
                resolve_sectioned_direct_font_faces, resolve_sectioned_table_flow,
                verify_direct_flow,
            },
        },
        ooxml::WordParts,
        xml::W,
    };

    const INPUT: &[u8] =
        include_bytes!("../../../../rocx-layout/tests/fixtures/physical-fixed-grid-table.docx");
    const TEXT: &str = "<w:r><w:t>text</w:t></w:r>";
    const BREAK: &str = "<w:r><w:br w:type='page'/></w:r>";

    fn document(body: &str) -> ImportedDocument {
        let mut doc = ImportedDocument::open(INPUT).unwrap();
        let mut root = doc.package.word(&doc.main).unwrap();
        let body_node = root.child_mut("w:body").unwrap();
        let table = body_node.child("w:tbl").unwrap().clone();
        let section = body_node.child("w:sectPr").unwrap().clone();
        let new_body = Node::parse(
            format!(
                "<w:body xmlns:w='{W}' xmlns:r='{}'>{body}</w:body>",
                crate::xml::R
            )
            .as_bytes(),
        )
        .unwrap();
        body_node.children = new_body
            .children
            .into_iter()
            .map(|child| match child {
                Content::Element(ref node) if node.name == "w:tbl" => {
                    Content::Element(table.clone())
                }
                _ => child,
            })
            .collect();
        body_node.push(section);
        doc.package.put(&doc.main, root).unwrap();
        doc
    }

    #[test]
    fn records_raw_body_and_inline_indexes_and_retains_break_run_size() {
        let doc = document(&format!(
            "<w:p>{TEXT}</w:p><w:tbl/>\
             <w:p><w:pPr><w:jc w:val='left'/></w:pPr>{TEXT}<!-- comment -->\
             <w:r><w:rPr><w:sz w:val='30'/></w:rPr><w:t>more</w:t></w:r>{BREAK}</w:p>\
             <w:p>{TEXT}</w:p><w:p>{TEXT}{BREAK}</w:p><w:p>{TEXT}</w:p>"
        ));
        let flow = resolve_sectioned_table_flow(&doc, 768).unwrap();
        assert_eq!(flow.trailing_page_breaks, [(2, 2), (4, 1)]);
        assert_eq!(flow.tables[0].geometry.body_index, 1);
        assert_eq!(flow.paragraphs[1].run_sizes, [768, 960, 768]);
        assert_eq!(flow.paragraphs[3].run_sizes, [768, 768]);
    }

    #[test]
    fn logical_start_in_break_pairs_requires_explicit_inactive_bidi() {
        for (bidi, accepted) in [
            ("<w:bidi w:val='0'/>", true),
            ("<w:bidi w:val='false'/>", true),
            ("<w:bidi w:val='off'/>", true),
            ("", false),
            ("<w:bidi/>", false),
            ("<w:bidi w:val='1'/>", false),
            ("<w:bidi w:val='False'/>", false),
            ("<w:bidi w:val='0' w:extra='1'/>", false),
            ("<w:bidi w:val='0'><w:p/></w:bidi>", false),
            ("<w:bidi w:val='0'/><w:bidi w:val='0'/>", false),
        ] {
            let props = format!("<w:pPr>{bidi}<w:jc w:val='start'/></w:pPr>");
            for (first, second) in [(&props[..], ""), ("", &props[..])] {
                let doc = document(&format!(
                    "<w:p>{first}{TEXT}{BREAK}</w:p><w:p>{second}{TEXT}</w:p>"
                ));
                let flow = resolve_sectioned_table_flow(&doc, 768);
                if accepted {
                    assert_eq!(flow.unwrap().trailing_page_breaks, [(0, 1)]);
                } else {
                    assert_eq!(flow.unwrap_err().rule(), Some(Rule::UnsupportedProfile));
                }
            }
        }
        let doc = document(&format!(
            "<w:p><w:pPr><w:bidi w:val='0'/><w:jc w:val='start'/></w:pPr>{TEXT}</w:p>"
        ));
        let error = verify_direct_flow(&doc).unwrap_err();
        assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
    }

    #[test]
    fn rejects_unsupported_breaks_and_participants() {
        for (name, current, following) in [
            ("leading", format!("{BREAK}{TEXT}"), TEXT),
            ("repeated", format!("{TEXT}{BREAK}{BREAK}"), TEXT),
            ("no prefix", BREAK.into(), TEXT),
            ("empty prefix run", format!("{TEXT}<w:r/>{BREAK}"), TEXT),
            ("nonfinal", format!("{TEXT}{BREAK}{TEXT}"), TEXT),
            (
                "shared",
                "<w:r><w:t>A</w:t><w:br w:type='page'/></w:r>".into(),
                TEXT,
            ),
            (
                "formatted break run",
                format!("{TEXT}<w:r><w:rPr/><w:br w:type='page'/></w:r>"),
                TEXT,
            ),
            (
                "clear attribute",
                format!("{TEXT}<w:r><w:br w:type='page' w:clear='none'/></w:r>"),
                TEXT,
            ),
            (
                "column",
                format!("{TEXT}<w:r><w:br w:type='column'/></w:r>"),
                TEXT,
            ),
            (
                "last rendered",
                format!("{TEXT}<w:r><w:lastRenderedPageBreak/></w:r>"),
                TEXT,
            ),
            (
                "linked break",
                format!("{TEXT}<w:hyperlink r:id='rId1'>{BREAK}</w:hyperlink>"),
                TEXT,
            ),
            (
                "nested break",
                format!("{TEXT}<w:ins w:id='1' w:author='A'>{BREAK}</w:ins>"),
                TEXT,
            ),
            ("tab", format!("{TEXT}<w:r><w:tab/></w:r>{BREAK}"), TEXT),
            (
                "line break",
                format!("{TEXT}<w:r><w:br/></w:r>{BREAK}"),
                TEXT,
            ),
            ("empty following paragraph", format!("{TEXT}{BREAK}"), ""),
            (
                "styled non-text follower",
                format!("{TEXT}{BREAK}"),
                "<w:r><w:cr/></w:r>",
            ),
            (
                "following special inline",
                format!("{TEXT}{BREAK}"),
                "<w:fldSimple w:instr='DATE'><w:r><w:t>1</w:t></w:r></w:fldSimple>",
            ),
        ] {
            let doc = document(&format!("<w:p>{current}</w:p><w:p>{following}</w:p>"));
            let error = resolve_sectioned_table_flow(&doc, 768).unwrap_err();
            assert_eq!(
                error.rule(),
                Some(Rule::UnsupportedProfile),
                "{name}: {error}"
            );
            assert!(
                error.to_string().contains("body block 0"),
                "{name}: {error}"
            );
            let error = resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap_err();
            assert_eq!(
                error.rule(),
                Some(Rule::UnsupportedProfile),
                "{name}: {error}"
            );
            if name == "following special inline" {
                assert_eq!(error.to_string(), "body block 1: unsupported w:fldSimple");
            } else {
                assert!(
                    error.to_string().contains("body block 0"),
                    "{name}: {error}"
                );
            }
        }
    }

    #[test]
    fn rejects_pagination_interactions_in_or_before_the_pair() {
        let before_break = format!("{TEXT}{BREAK}");
        for property in [
            "<w:keepNext/>",
            "<w:keepLines/>",
            "<w:widowControl/>",
            "<w:pageBreakBefore/>",
            "<w:sectPr/>",
        ] {
            let props = format!("<w:pPr>{property}</w:pPr>");
            for (first, second) in [(&props[..], ""), ("", &props[..])] {
                let doc = document(&format!(
                    "<w:p>{first}{before_break}</w:p><w:p>{second}{TEXT}</w:p>"
                ));
                let error = resolve_sectioned_table_flow(&doc, 768).unwrap_err();
                assert_eq!(
                    error.rule(),
                    Some(Rule::UnsupportedProfile),
                    "{property}: {error}"
                );
                assert!(
                    error.to_string().contains("body block 0"),
                    "{property}: {error}"
                );
                let error = resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap_err();
                assert_eq!(
                    error.rule(),
                    Some(Rule::UnsupportedProfile),
                    "{property}: {error}"
                );
                assert!(
                    error.to_string().contains("body block 0"),
                    "{property}: {error}"
                );
            }
        }
        for next in ["", "<w:tbl/>", "<w:p><w:r><w:t/></w:r></w:p>", "<w:p/>"] {
            let doc = document(&format!("<w:p>{before_break}</w:p>{next}"));
            assert!(resolve_sectioned_table_flow(&doc, 768).is_err(), "{next}");
            assert!(
                resolve_sectioned_direct_font_faces(&doc, 768, "Primary").is_err(),
                "{next}"
            );
        }
        let doc = document(&format!(
            "<w:p><w:pPr><w:keepNext/></w:pPr>{TEXT}</w:p>\
             <w:p>{before_break}</w:p><w:p>{TEXT}</w:p>"
        ));
        let error = resolve_sectioned_table_flow(&doc, 768).unwrap_err();
        assert!(
            error.to_string().contains("cannot follow keep-with-next"),
            "{error}"
        );
        let error = resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap_err();
        assert!(
            error.to_string().contains("cannot follow keep-with-next"),
            "{error}"
        );
    }

    #[test]
    fn leaves_other_raw_openings_and_ordinary_line_breaks_unchanged() {
        let column = document("<w:p><w:r><w:br w:type='column'/></w:r></w:p>");
        // Older raw verifiers defer break types to their typed projection.
        assert!(verify_direct_flow(&column).is_ok());
        assert!(resolve_sectioned_table_flow(&column, 768).is_err());
        let lines = document("<w:p><w:r><w:br/><w:br w:type='textWrapping'/><w:cr/></w:r></w:p>");
        let flow = resolve_sectioned_table_flow(&lines, 768).unwrap();
        assert!(flow.trailing_page_breaks.is_empty());
        assert_eq!(flow.paragraphs[0].run_sizes, [768]);
    }
}
