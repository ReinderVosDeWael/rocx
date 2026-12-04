//! Display only package-stored text. No instruction is evaluated.
use super::{Check, Children, Node, Profile, RUN_IDS, attrs, content, run};
use crate::{BookmarkName, xml::Content};

/// Guarded stored text in a direct field or content control.
#[derive(Debug, PartialEq, Eq)]
pub struct ResolvedStoredInline {
    pub inline_index: usize,
    pub text: String,
    pub kind: StoredInlineKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoredInlineKind {
    SimpleField,
    /// Direct begin, instruction, separator, cached runs, and end.
    ComplexField {
        run_count: usize,
    },
    Control,
}

pub(super) fn verify_shape(field: &Node) -> Check {
    attrs(field, &["w:instr", "w:dirty", "w:fldLock"])?;
    content(field, Children::Elements)?;
    match field.get("w:instr").map(str::trim) {
        Some(code) if is_static_instruction(code) => {}
        Some("PAGE" | "NUMPAGES") => require_locked(field, "simple", "PAGE and NUMPAGES")?,
        Some(code) if is_bare_ref(code) => require_locked(field, "simple", "REF")?,
        _ => {
            return Err("w:fldSimple requires a bare DATE, TIME, AUTHOR, TITLE, SUBJECT, PAGE, NUMPAGES or REF instruction".into());
        }
    }
    if !clean_flags(field) {
        return Err("w:fldSimple requires a clean stored result".into());
    }
    verify_plain_text(field)
}

pub(super) fn verify_story_field(field: &Node) -> Check {
    if !matches!(
        field.get("w:instr").map(str::trim),
        Some("AUTHOR" | "TITLE" | "SUBJECT" | "PAGE" | "NUMPAGES")
    ) {
        return Err(
            "story field requires a bare AUTHOR, TITLE, SUBJECT, PAGE or NUMPAGES instruction"
                .into(),
        );
    }
    verify_shape(field)
}

fn is_static_instruction(instruction: &str) -> bool {
    matches!(
        instruction,
        "DATE" | "TIME" | "AUTHOR" | "TITLE" | "SUBJECT"
    )
}

fn is_bare_ref(instruction: &str) -> bool {
    let mut tokens = instruction.split_ascii_whitespace();
    matches!((tokens.next(), tokens.next(), tokens.next()),
        (Some("REF"), Some(name), None) if BookmarkName::new(name).is_ok())
}

fn require_locked(field: &Node, kind: &str, instruction: &str) -> Check {
    if matches!(field.get("w:fldLock"), Some("true" | "1" | "on")) {
        Ok(())
    } else {
        Err(format!(
            "{kind} {instruction} require an explicitly locked cache"
        ))
    }
}

fn clean_flags(field: &Node) -> bool {
    matches!(field.get("w:dirty"), None | Some("false" | "0" | "off"))
        && matches!(
            field.get("w:fldLock"),
            None | Some("true" | "1" | "on" | "false" | "0" | "off")
        )
}

pub(super) fn starts_complex(run: &Node) -> bool {
    run.name == "w:r"
        && run.child("w:fldChar").and_then(|n| n.get("w:fldCharType")) == Some("begin")
}

fn standalone_leaf<'a>(node: &'a Node, tag: &str) -> Result<&'a Node, String> {
    if node.name == "w:r" {
        attrs(node, RUN_IDS)?;
        content(node, Children::Elements)?;
        let mut leaves = node.elements();
        if let (Some(leaf), None) = (leaves.next(), leaves.next())
            && leaf.name == tag
        {
            return Ok(leaf);
        }
    }
    Err(format!("complex field requires a standalone {tag} run"))
}

fn marker<'a>(node: &'a Node, kind: &str) -> Result<&'a Node, String> {
    let leaf = standalone_leaf(node, "w:fldChar")?;
    let allowed = if kind == "begin" {
        &["w:fldCharType", "w:dirty", "w:fldLock"][..]
    } else {
        &["w:fldCharType"][..]
    };
    attrs(leaf, allowed)?;
    if leaf.get("w:fldCharType") != Some(kind) || !leaf.children.is_empty() {
        return Err(format!("complex field requires an empty {kind} marker"));
    }
    if !clean_flags(leaf) {
        return Err("complex field requires a clean stored result".into());
    }
    Ok(leaf)
}

pub(super) fn complex<'a>(
    begin: &Node,
    mut remaining: impl Iterator<Item = &'a Node>,
) -> Result<(usize, String), String> {
    let begin = marker(begin, "begin")?;
    let missing = || "incomplete complex field in body paragraph".to_owned();
    let code = standalone_leaf(remaining.next().ok_or_else(missing)?, "w:instrText")?;
    attrs(code, &["xml:space"])?;
    let instruction = code
        .children
        .iter()
        .map(|child| match child {
            Content::Text(text) => Ok(text.as_str()),
            _ => Err("complex field requires a text-only instruction".to_owned()),
        })
        .collect::<Result<String, _>>()?;
    if !matches!(code.get("xml:space"), None | Some("preserve" | "default")) {
        return Err("complex field instruction has unsupported xml:space".into());
    }
    match instruction.trim() {
        code if is_static_instruction(code) => {}
        "PAGE" | "NUMPAGES" => require_locked(begin, "complex", "PAGE and NUMPAGES")?,
        code if is_bare_ref(code) => require_locked(begin, "complex", "REF")?,
        _ => {
            return Err("complex field requires a bare DATE, TIME, AUTHOR, TITLE, SUBJECT, PAGE, NUMPAGES or REF instruction".into());
        }
    }
    marker(remaining.next().ok_or_else(missing)?, "separate")?;
    let mut text = String::new();
    let mut run_count = 3;
    for node in remaining {
        run_count += 1;
        if node.name == "w:r" && node.child("w:fldChar").is_some() {
            marker(node, "end")?;
            return if text.is_empty() {
                Err("complex field requires nonempty stored text".into())
            } else {
                Ok((run_count, text))
            };
        }
        verify_text_run(node)?;
        text.extend(run_text_parts(node));
    }
    Err(missing())
}

pub(super) fn verify_plain_text(container: &Node) -> Check {
    for result in container.elements() {
        verify_text_run(result)?;
    }
    if !text_parts(container).any(|part| !part.is_empty()) {
        return Err("expected nonempty stored text".into());
    }
    Ok(())
}

fn verify_text_run(result: &Node) -> Check {
    if result.name != "w:r" || !result.elements().all(|child| child.name == "w:t") {
        return Err("expected ordinary unformatted stored text".into());
    }
    run(result, Profile::Plain)
}

pub(super) fn collect(body: &Node) -> Vec<Vec<ResolvedStoredInline>> {
    body.elements()
        .filter(|paragraph| paragraph.name == "w:p")
        .map(|paragraph| {
            let mut inlines = paragraph
                .elements()
                .filter(|node| node.name != "w:pPr")
                .enumerate();
            let mut stored = Vec::new();
            while let Some((inline_index, node)) = inlines.next() {
                let (kind, text) = match node.name.as_str() {
                    "w:fldSimple" => (StoredInlineKind::SimpleField, text_parts(node).collect()),
                    "w:sdt" => (
                        StoredInlineKind::Control,
                        super::inline_controls::stored_text(node),
                    ),
                    _ if starts_complex(node) => {
                        let (run_count, text) = complex(node, inlines.by_ref().map(|(_, n)| n))
                            .expect("guarded complex field");
                        (StoredInlineKind::ComplexField { run_count }, text)
                    }
                    _ => continue,
                };
                stored.push(ResolvedStoredInline {
                    inline_index,
                    text,
                    kind,
                });
            }
            stored
        })
        .collect()
}

pub(super) fn text_parts(field: &Node) -> impl Iterator<Item = &str> {
    field.elements().flat_map(run_text_parts)
}

fn run_text_parts(run: &Node) -> impl Iterator<Item = &str> {
    run.elements()
        .flat_map(|text| text.children.iter())
        .filter_map(|child| match child {
            Content::Text(text) => Some(text.as_str()),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_fields_that_would_require_more_than_rendering_stored_plain_text() {
        let field = |attrs: &str, cached: &str| {
            Node::parse(
                format!(
                    "<w:fldSimple xmlns:w='{}' {attrs}>{cached}</w:fldSimple>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let text = "<w:r><w:t>stored</w:t></w:r>";
        assert!(verify_shape(&field("w:instr=' DATE ' w:dirty='0'", text)).is_ok());
        for instruction in ["AUTHOR", "TITLE", "SUBJECT"] {
            assert!(verify_shape(&field(&format!("w:instr=' {instruction} '"), text)).is_ok());
            assert!(
                verify_story_field(&field(&format!("w:instr=' {instruction} '"), text)).is_ok()
            );
        }
        assert!(verify_story_field(&field("w:instr='PAGE' w:fldLock='1'", text)).is_ok());
        assert!(verify_story_field(&field("w:instr='NUMPAGES' w:fldLock='on'", text)).is_ok());
        for attrs in [
            "w:instr='PAGE'",
            "w:instr='NUMPAGES' w:fldLock='0'",
            "w:instr='DATE'",
            "w:instr='AUTHOR' w:dirty='1'",
            "w:instr='TITLE \\* MERGEFORMAT'",
        ] {
            assert!(verify_story_field(&field(attrs, text)).is_err(), "{attrs}");
        }
        for attrs in [
            "",
            "w:instr='DATE' w:dirty='1'",
            "w:instr='INCLUDETEXT'",
            "w:instr='TIME switch'",
            "w:instr='TITLE \\* MERGEFORMAT'",
            "w:instr='TITLE' w:dirty='true'",
            "w:instr='AUTHOR' w:fldLock='invalid'",
            "w:instr='PAGE'",
            "w:instr='NUMPAGES' w:fldLock='off'",
            "w:instr='PAGE' w:fldLock='true' w:dirty='on'",
            "w:instr='NUMPAGES \\* MERGEFORMAT' w:fldLock='1'",
        ] {
            assert!(verify_shape(&field(attrs, text)).is_err(), "{attrs}");
        }
        for code in ["PAGE", "NUMPAGES"] {
            for lock in ["1", "true", "on"] {
                let attrs = format!("w:instr=' {code} ' w:fldLock='{lock}'");
                assert!(verify_shape(&field(&attrs, text)).is_ok(), "{attrs}");
            }
        }
        for cached in [
            "",
            "<w:r><w:fldChar w:fldCharType='begin'/></w:r>",
            "<w:fldSimple w:instr='DATE'><w:r><w:t>x</w:t></w:r></w:fldSimple>",
            "<w:r><w:rPr><w:b/></w:rPr><w:t>x</w:t></w:r>",
        ] {
            assert!(
                verify_shape(&field("w:instr='DATE'", cached)).is_err(),
                "{cached}"
            );
        }
    }

    #[test]
    fn complex_field_requires_one_clean_balanced_flat_span() {
        use super::super::paragraph;
        const BEGIN: &str = "<w:r><w:fldChar w:fldCharType='begin' w:dirty='0'/></w:r>";
        const CODE: &str = "<w:r><w:instrText xml:space='preserve'> DATE </w:instrText></w:r>";
        const SEP: &str = "<w:r><w:fldChar w:fldCharType='separate'/></w:r>";
        const TEXT: &str = "<w:r><w:t>Stored</w:t></w:r>";
        const END: &str = "<w:r><w:fldChar w:fldCharType='end'/></w:r>";
        let parse = |markup| {
            Node::parse(format!("<w:p xmlns:w='{}'>{markup}</w:p>", crate::xml::W).as_bytes())
                .unwrap()
        };
        let clean = format!("{BEGIN}{CODE}{SEP}{TEXT}{TEXT}{END}");
        let node = parse(clean.clone());
        assert!(paragraph(&node, Profile::SectionedTableFlow).is_ok());
        assert!(paragraph(&node, Profile::Plain).is_err());
        assert_eq!(
            complex(node.elements().next().unwrap(), node.elements().skip(1)),
            Ok((6, "StoredStored".into()))
        );
        for markup in [
            clean.replace("w:dirty='0'", "w:dirty='1'"),
            clean.replace("w:dirty='0'", "w:fldLock='unknown'"),
            clean.replace("DATE", "DATE \\@ YYYY"),
            clean.replace("DATE", "INCLUDETEXT"),
            clean.replace(CODE, ""),
            format!("{BEGIN}{CODE}{CODE}{SEP}{TEXT}{END}"),
            clean.replace(SEP, ""),
            clean.replace(END, ""),
            format!("{clean}{END}"),
            format!("{BEGIN}{CODE}{SEP}{END}"),
            format!("{BEGIN}{CODE}{SEP}{clean}{END}"),
            format!("{BEGIN}{CODE}{SEP}<w:fldSimple w:instr='DATE'>{TEXT}</w:fldSimple>{END}"),
            clean.replace(TEXT, "<w:r><w:rPr><w:b/></w:rPr><w:t>Cached</w:t></w:r>"),
            clean.replace(TEXT, "<w:r><w:tab/></w:r>"),
            clean.replace(TEXT, "<w:r><w:t>A<w:br/>B</w:t></w:r>"),
            clean.replace(
                "<w:fldChar w:fldCharType='end'/>",
                "<w:fldChar w:fldCharType='end'/><w:t>x</w:t>",
            ),
        ] {
            assert!(
                paragraph(&parse(markup.clone()), Profile::SectionedTableFlow).is_err(),
                "{markup}"
            );
        }
    }

    #[test]
    fn complex_metadata_field_is_a_cache_not_a_metadata_query_or_setter() {
        let span = |instruction: &str, dirty: &str, cache: &str| {
            Node::parse(
                format!(
                    "<w:p xmlns:w='{}'>\
                     <w:r><w:fldChar w:fldCharType='begin' w:dirty='{dirty}'/></w:r>\
                     <w:r><w:instrText> {instruction} </w:instrText></w:r>\
                     <w:r><w:fldChar w:fldCharType='separate'/></w:r>\
                     {cache}<w:r><w:fldChar w:fldCharType='end'/></w:r></w:p>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let qualify = |p: &Node| complex(p.elements().next().unwrap(), p.elements().skip(1));
        const CACHE: &str = "<w:r><w:t>Snapshot</w:t></w:r>";
        for instruction in ["AUTHOR", "TITLE", "SUBJECT"] {
            assert_eq!(
                qualify(&span(instruction, "0", CACHE)),
                Ok((5, "Snapshot".into()))
            );
        }
        for instruction in [
            "AUTHOR NewAuthor",
            "TITLE \\* MERGEFORMAT",
            "SUBJECT Extra",
            "DOCPROPERTY Title",
        ] {
            assert!(
                qualify(&span(instruction, "0", CACHE))
                    .unwrap_err()
                    .contains("requires a bare")
            );
        }
        assert_eq!(
            qualify(&span("AUTHOR", "1", CACHE)).unwrap_err(),
            "complex field requires a clean stored result"
        );
        let nested_cache = format!(
            "<w:r><w:fldChar w:fldCharType='begin'/></w:r>\
             <w:r><w:instrText>TITLE</w:instrText></w:r>\
             <w:r><w:fldChar w:fldCharType='separate'/></w:r>\
             {CACHE}<w:r><w:fldChar w:fldCharType='end'/></w:r>"
        );
        assert_eq!(
            qualify(&span("AUTHOR", "0", &nested_cache)).unwrap_err(),
            "complex field requires an empty end marker"
        );
        let rich = span(
            "AUTHOR",
            "0",
            "<w:r><w:rPr><w:b/></w:rPr><w:t>x</w:t></w:r>",
        );
        assert_eq!(
            qualify(&rich).unwrap_err(),
            "expected ordinary unformatted stored text"
        );
    }

    #[test]
    fn complex_page_fields_require_an_explicit_lock_and_clean_plain_text() {
        let verify = |code: &str, flags: &str, cache: &str| {
            let paragraph = Node::parse(
                format!(
                    "<w:p xmlns:w='{}'>\
                     <w:r><w:fldChar w:fldCharType='begin' {flags}/></w:r>\
                     <w:r><w:instrText> {code} </w:instrText></w:r>\
                     <w:r><w:fldChar w:fldCharType='separate'/></w:r>\
                     {cache}<w:r><w:fldChar w:fldCharType='end'/></w:r></w:p>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap();
            complex(
                paragraph.elements().next().unwrap(),
                paragraph.elements().skip(1),
            )
        };
        const CACHE: &str = "<w:r><w:t>Saved value</w:t></w:r>";
        for code in ["PAGE", "NUMPAGES"] {
            for flag in ["true", "1", "on"] {
                assert_eq!(
                    verify(code, &format!("w:fldLock='{flag}' w:dirty='off'"), CACHE),
                    Ok((5, "Saved value".into()))
                );
            }
            for flags in ["", "w:fldLock='false'", "w:fldLock='0'", "w:fldLock='off'"] {
                assert_eq!(
                    verify(code, flags, CACHE).unwrap_err(),
                    "complex PAGE and NUMPAGES require an explicitly locked cache"
                );
            }
            for (flags, cache) in [
                ("w:fldLock='true' w:dirty='1'", CACHE),
                ("w:fldLock='invalid'", CACHE),
                ("w:fldLock='true'", ""),
                (
                    "w:fldLock='true'",
                    "<w:r><w:rPr><w:b/></w:rPr><w:t>x</w:t></w:r>",
                ),
            ] {
                assert!(verify(code, flags, cache).is_err());
            }
        }
        assert!(verify("PAGE \\* ROMAN", "w:fldLock='true'", CACHE).is_err());
    }

    #[test]
    fn authored_metadata_fields_use_the_declared_cache_in_both_forms() {
        use crate::editor::ImportedDocument;
        use crate::ooxml::WordParts;
        use crate::{
            Document, Field, FieldForm, FieldInstruction, FieldProperties, Paragraph, Section,
            TextRun,
        };
        use futures_executor::block_on;

        let render = |form| {
            let field = Field::new(
                FieldInstruction::raw(" TITLE ").unwrap(),
                vec![TextRun::new("[saved title cache]").into()],
            )
            .with_properties(FieldProperties {
                form,
                dirty: Some(false),
                locked: Some(true),
            });
            let paragraph =
                Paragraph::from_children(vec![TextRun::new("See ").into(), field.into()]);
            let docx = block_on(
                Document::new(vec![Section::new(vec![paragraph.into()]).into()]).resolve(),
            )
            .unwrap()
            .to_docx()
            .unwrap();
            let doc = ImportedDocument::open(&docx).unwrap();
            doc.package.word(&doc.main).unwrap()
        };
        for (form, kind) in [
            (FieldForm::Simple, StoredInlineKind::SimpleField),
            (
                FieldForm::Complex,
                StoredInlineKind::ComplexField { run_count: 5 },
            ),
        ] {
            let compiled = render(form);
            let body =
                super::super::verify_document_profile(&compiled, Profile::SectionedTableFlow)
                    .unwrap();
            let stored = collect(body);
            assert_eq!(stored.len(), 1);
            let [field] = stored[0].as_slice() else {
                panic!("expected one stored field");
            };
            assert_eq!(field.inline_index, 1);
            assert_eq!(field.kind, kind);
            assert_eq!(field.text, "[saved title cache]");
        }
    }
}
