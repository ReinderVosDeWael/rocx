//! Direct unbound plain-text controls with package-stored content only.
use super::{Check, Children, Node, attrs, content, stored_fields, unique_properties};

pub(super) fn verify_shape(control: &Node) -> Check {
    attrs(control, &[])?;
    content(control, Children::Elements)?;
    let mut children = control.elements();
    let (Some(props), Some(payload), None) = (children.next(), children.next(), children.next())
    else {
        return Err(
            "inline plain-text control requires properties followed by stored content".into(),
        );
    };
    if props.name != "w:sdtPr" || payload.name != "w:sdtContent" {
        return Err("inline plain-text control requires w:sdtPr followed by w:sdtContent".into());
    }
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    unique_properties(props)?;
    if props.child("w:text").is_none() {
        return Err("inline content control requires explicit plain-text type".into());
    }
    for prop in props.elements() {
        match prop.name.as_str() {
            "w:alias" | "w:tag" => {
                attrs(prop, &["w:val"])?;
                if prop.get("w:val").is_none() {
                    return Err("control tag and alias require a value".into());
                }
            }
            "w:id" => {
                attrs(prop, &["w:val"])?;
                if prop
                    .get("w:val")
                    .and_then(crate::ooxml::decimal_id)
                    .is_none()
                {
                    return Err("invalid content-control ID".into());
                }
            }
            "w:text" => {
                attrs(prop, &["w:multiLine"])?;
                if !matches!(prop.get("w:multiLine"), None | Some("0" | "off" | "false")) {
                    return Err("multiline text controls are unsupported".into());
                }
            }
            _ => return Err(format!("unsupported inline control property {}", prop.name)),
        }
        content(prop, Children::Empty)?;
    }
    attrs(payload, &[])?;
    content(payload, Children::Elements)?;
    stored_fields::verify_plain_text(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_direct_unbound_plain_text_without_placeholder_or_multiline() {
        let check = |props, payload| {
            let html = format!(
                "<w:sdt xmlns:w='{}'><w:sdtPr>{props}</w:sdtPr><w:sdtContent>{payload}</w:sdtContent></w:sdt>",
                crate::xml::W
            );
            verify_shape(&Node::parse(html.as_bytes()).unwrap())
        };
        let text = "<w:r><w:t>Stored</w:t></w:r>";
        assert!(check("<w:alias w:val='Note'/><w:tag w:val='key'/><w:text/>", text).is_ok());
        for props in [
            "",
            "<w:richText/>",
            "<w:text w:multiLine='1'/>",
            "<w:dataBinding/><w:text/>",
            "<w:showingPlcHdr/><w:text/>",
            "<w:placeholder/><w:text/>",
        ] {
            assert!(check(props, text).is_err(), "{props}");
        }
        for payload in ["", "<w:p/>", "<w:sdt/>", "<w:r><w:br/></w:r>"] {
            assert!(check("<w:text/>", payload).is_err(), "{payload}");
        }
    }
}
