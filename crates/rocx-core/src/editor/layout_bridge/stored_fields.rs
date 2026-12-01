//! Display only package-stored text. No instruction is evaluated.
use super::{Check, Children, Node, Profile, attrs, content, run};
use crate::xml::Content;

/// Guarded stored plain text in a direct simple field or content control.
#[derive(Debug)]
pub struct ResolvedStoredInline {
    pub inline_index: usize,
    pub text: String,
    /// The stored text is inside a control rather than a simple field.
    pub control: bool,
}

pub(super) fn verify_shape(field: &Node) -> Check {
    attrs(field, &["w:instr", "w:dirty", "w:fldLock"])?;
    content(field, Children::Elements)?;
    if !matches!(field.get("w:instr").map(str::trim), Some("DATE" | "TIME")) {
        return Err("w:fldSimple requires a bare DATE or TIME instruction".into());
    }
    if !matches!(field.get("w:dirty"), None | Some("false" | "0" | "off"))
        || !matches!(
            field.get("w:fldLock"),
            None | Some("true" | "1" | "on" | "false" | "0" | "off")
        )
    {
        return Err("w:fldSimple requires a clean stored result".into());
    }
    verify_plain_text(field)
}

pub(super) fn verify_plain_text(container: &Node) -> Check {
    for result in container.elements() {
        if result.name != "w:r" || !result.elements().all(|child| child.name == "w:t") {
            return Err("expected ordinary unformatted stored text".into());
        }
        run(result, Profile::Plain)?;
    }
    if !text_parts(container).any(|part| !part.is_empty()) {
        return Err("expected nonempty stored text".into());
    }
    Ok(())
}

pub(super) fn collect(body: &Node) -> Vec<Vec<ResolvedStoredInline>> {
    body.elements()
        .filter(|paragraph| paragraph.name == "w:p")
        .map(|paragraph| {
            paragraph
                .elements()
                .filter(|node| node.name != "w:pPr")
                .enumerate()
                .filter_map(|(inline_index, node)| {
                    let (container, control) = match node.name.as_str() {
                        "w:fldSimple" => (node, false),
                        "w:sdt" => (
                            node.child("w:sdtContent").expect("guarded inline control"),
                            true,
                        ),
                        _ => return None,
                    };
                    Some(ResolvedStoredInline {
                        inline_index,
                        text: text_parts(container).collect(),
                        control,
                    })
                })
                .collect()
        })
        .collect()
}

pub(super) fn text_parts(field: &Node) -> impl Iterator<Item = &str> {
    field
        .elements()
        .flat_map(Node::elements)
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
        let field = |attrs, cached| {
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
        for attrs in [
            "",
            "w:instr='DATE' w:dirty='1'",
            "w:instr='INCLUDETEXT'",
            "w:instr='TIME switch'",
        ] {
            assert!(verify_shape(&field(attrs, text)).is_err(), "{attrs}");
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
}
