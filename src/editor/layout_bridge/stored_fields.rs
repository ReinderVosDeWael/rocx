//! Display only package-stored text. No instruction is evaluated.
use super::{Check, Children, Node, Profile, attrs, content, run};
use crate::xml::Content;

/// A direct simple field with a guarded plain cached result.
#[derive(Debug)]
pub struct ResolvedStoredField {
    pub inline_index: usize,
    pub text: String,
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
    for result in field.elements() {
        if result.name != "w:r" || !result.elements().all(|child| child.name == "w:t") {
            return Err("w:fldSimple requires ordinary unformatted stored text".into());
        }
        run(result, Profile::Plain)?;
    }
    if result_text(field).is_empty() {
        return Err("w:fldSimple requires a nonempty stored result".into());
    }
    Ok(())
}

pub(super) fn collect(body: &Node) -> Vec<Vec<ResolvedStoredField>> {
    body.elements()
        .filter(|paragraph| paragraph.name == "w:p")
        .map(|paragraph| {
            paragraph
                .elements()
                .filter(|node| node.name != "w:pPr")
                .enumerate()
                .filter(|(_, node)| node.name == "w:fldSimple")
                .map(|(inline_index, field)| ResolvedStoredField {
                    inline_index,
                    text: result_text(field),
                })
                .collect()
        })
        .collect()
}

fn result_text(field: &Node) -> String {
    field
        .elements()
        .flat_map(Node::elements)
        .flat_map(|text| text.children.iter())
        .filter_map(|child| match child {
            Content::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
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
