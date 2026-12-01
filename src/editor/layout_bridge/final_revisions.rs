//! Guard direct text-only revisions for the final-text display policy.
use super::{Check, Children, Node, Profile, RUN_IDS, attrs, content, run};

pub(super) fn verify_shape(revision: &Node) -> Check {
    attrs(revision, &["w:id", "w:author", "w:date"])?;
    content(revision, Children::Elements)?;
    if revision
        .get("w:id")
        .and_then(crate::ooxml::decimal_id)
        .is_none()
        || revision.get("w:author").is_none_or(str::is_empty)
        || revision.elements().next().is_none()
    {
        return Err("expected a direct text revision with an ID, author and result runs".into());
    }
    let deleted = revision.name == "w:del";
    for child in revision.elements() {
        if child.name != "w:r" || child.elements().next().is_none() {
            return Err("tracked revision requires ordinary text-only runs".into());
        }
        if deleted {
            attrs(child, RUN_IDS)?;
            content(child, Children::Elements)?;
            for text in child.elements() {
                if text.name != "w:delText" {
                    return Err("tracked deletion requires direct w:delText".into());
                }
                attrs(text, &["xml:space"])?;
                content(text, Children::Text)?;
                if !matches!(text.get("xml:space"), None | Some("default" | "preserve")) {
                    return Err("unsupported w:delText xml:space value".into());
                }
            }
        } else {
            if !child.elements().all(|node| node.name == "w:t") {
                return Err("tracked insertion requires direct unformatted w:t".into());
            }
            run(child, Profile::Plain)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuse_nested_or_structural_content_in_text_revisions() {
        let checked = |kind, children| {
            let xml = format!(
                "<w:{kind} xmlns:w='{}' w:id='1' w:author='A'>{children}</w:{kind}>",
                crate::xml::W
            );
            verify_shape(&Node::parse(xml.as_bytes()).unwrap())
        };
        assert!(checked("ins", "<w:r><w:t>inserted</w:t></w:r>").is_ok());
        assert!(checked("del", "<w:r><w:delText>deleted</w:delText></w:r>").is_ok());
        for (kind, value) in [
            ("ins", "<w:r><w:br/></w:r>"),
            ("ins", "<w:r><w:rPr><w:b/></w:rPr><w:t>text</w:t></w:r>"),
            (
                "ins",
                "<w:del w:id='2' w:author='A'><w:r><w:delText>x</w:delText></w:r></w:del>",
            ),
            ("del", "<w:r><w:t>text</w:t></w:r>"),
            ("del", "<w:r><w:drawing/></w:r>"),
        ] {
            assert!(checked(kind, value).is_err(), "{kind}: {value}");
        }
    }
}
