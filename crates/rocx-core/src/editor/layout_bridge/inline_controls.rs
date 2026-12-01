//! Direct unbound plain-text and drop-down controls with package-stored content only.
use std::collections::BTreeSet;

use super::{Check, Children, Node, attrs, content, stored_fields, unique_properties};

pub(super) fn verify_shape(control: &Node) -> Check {
    attrs(control, &[])?;
    content(control, Children::Elements)?;
    let mut children = control.elements();
    let (Some(props), Some(payload), None) = (children.next(), children.next(), children.next())
    else {
        return Err("inline control requires properties followed by stored content".into());
    };
    if props.name != "w:sdtPr" || payload.name != "w:sdtContent" {
        return Err("inline control requires w:sdtPr followed by w:sdtContent".into());
    }
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    unique_properties(props)?;
    let dropdown = props.child("w:dropDownList");
    if props.child("w:text").is_some() == dropdown.is_some() {
        return Err(
            "inline content control requires exactly one explicit text or drop-down type".into(),
        );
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
            "w:dropDownList" => continue,
            _ => return Err(format!("unsupported inline control property {}", prop.name)),
        }
        content(prop, Children::Empty)?;
    }
    attrs(payload, &[])?;
    content(payload, Children::Elements)?;
    stored_fields::verify_plain_text(payload)?;
    if let Some(list) = dropdown {
        verify_selection(list, payload)?;
    }
    Ok(())
}

fn verify_selection(list: &Node, payload: &Node) -> Check {
    attrs(list, &["w:lastValue"])?;
    content(list, Children::Elements)?;
    let selected = list
        .get("w:lastValue")
        .ok_or("drop-down control requires an explicit stored selection")?;
    let mut values = BTreeSet::new();
    let mut selected_label = None;
    for item in list.elements() {
        if item.name != "w:listItem" {
            return Err(format!("unsupported drop-down item {}", item.name));
        }
        attrs(item, &["w:displayText", "w:value"])?;
        content(item, Children::Empty)?;
        let (Some(label), Some(value)) = (item.get("w:displayText"), item.get("w:value")) else {
            return Err("drop-down items require explicit display text and values".into());
        };
        if label.is_empty() || label.contains(['\t', '\r', '\n']) || value.is_empty() {
            return Err(
                "drop-down items require nonempty values and nonempty single-line display text"
                    .into(),
            );
        }
        if !values.insert(value) {
            return Err("duplicate drop-down item value".into());
        }
        if value == selected {
            selected_label = Some(label);
        }
    }
    let label = selected_label.ok_or("drop-down stored selection must identify a list item")?;
    if payload.elements().count() != 1 || !payload.elements().all(|run| run.elements().count() == 1)
    {
        return Err("drop-down stored selection requires one unformatted text run".into());
    }
    if stored_fields::text_parts(payload).collect::<String>() != label {
        return Err("drop-down cached text must match the stored selection display text".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(props: &str, payload: &str) -> Check {
        let xml = format!(
            "<w:sdt xmlns:w='{}'><w:sdtPr>{props}</w:sdtPr><w:sdtContent>{payload}</w:sdtContent></w:sdt>",
            crate::xml::W
        );
        verify_shape(&Node::parse(xml.as_bytes()).unwrap())
    }

    #[test]
    fn require_direct_unbound_plain_text_without_placeholder_or_multiline() {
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

    #[test]
    fn require_explicit_drop_down_selection_matching_the_flat_cache() {
        let item = "<w:listItem w:displayText='Stored &amp; set' w:value='key'/>";
        let list = format!("<w:dropDownList w:lastValue='key'>{item}</w:dropDownList>");
        let text = "<w:r><w:t>Stored &amp; set</w:t></w:r>";
        assert!(check(&list, text).is_ok());
        for props in [
            list.replace(" w:lastValue='key'", ""),
            list.replace("w:lastValue='key'", "w:lastValue='missing'"),
            list.replace(item, &format!("{item}{item}")),
            list.replace("w:displayText=", "w:bogus="),
            list.replace(" w:value='key'", ""),
            list.replace("Stored &amp; set", ""),
            list.replace("Stored &amp; set", "Stored&#10;set"),
            list.replace("w:listItem", "w:unknown"),
            list.replace("/>", "><w:r/></w:listItem>"),
            format!("{list}<w:text/>"),
            format!("{list}<w:comboBox/>"),
            format!("{list}<w:dataBinding/>"),
            format!("{list}<w:placeholder/>"),
            format!("{list}<w:showingPlcHdr/>"),
        ] {
            assert!(check(&props, text).is_err(), "{props}");
        }
        for payload in [
            "<w:r><w:t>key</w:t></w:r>",
            "<w:r><w:rPr><w:b/></w:rPr><w:t>Stored &amp; set</w:t></w:r>",
            "<w:r><w:t>Stored &amp;</w:t></w:r><w:r><w:t xml:space='preserve'> set</w:t></w:r>",
            "<w:p><w:r><w:t>Stored &amp; set</w:t></w:r></w:p>",
        ] {
            assert!(check(&list, payload).is_err(), "{payload}");
        }
    }

    #[test]
    fn authored_drop_down_uses_display_text_not_the_selection_key() {
        use crate::editor::ImportedDocument;
        use crate::ooxml::WordParts;
        use crate::{
            ContentControlListItem, ContentControlProperties, ContentControlText, Document,
            InlineContentControl, Paragraph, Section, TextRun,
        };
        use futures_executor::block_on;

        let control = InlineContentControl::new(vec![TextRun::new("Saved & ready").into()])
            .with_properties(
                ContentControlProperties::default()
                    .with_alias("Status")
                    .with_tag("status")
                    .with_id(9)
                    .with_text(ContentControlText::DropDown {
                        items: vec![ContentControlListItem {
                            display_text: "Saved & ready".into(),
                            value: "ready-key".into(),
                        }],
                        selected: "ready-key".into(),
                    }),
            );
        let paragraph = Paragraph::from_children(vec![TextRun::new("See ").into(), control.into()]);
        let docx =
            block_on(Document::new(vec![Section::new(vec![paragraph.into()]).into()]).resolve())
                .unwrap()
                .to_docx()
                .unwrap();
        let doc = ImportedDocument::open(&docx).unwrap();
        let root = doc.package.word(&doc.main).unwrap();
        let body =
            super::super::verify_document_profile(&root, super::super::Profile::SectionedTableFlow)
                .unwrap();
        let paragraphs = stored_fields::collect(body);
        let [paragraph] = paragraphs.as_slice() else {
            panic!("expected one paragraph");
        };
        let [stored] = paragraph.as_slice() else {
            panic!("expected one stored inline");
        };
        assert_eq!(stored.inline_index, 1);
        assert_eq!(stored.text, "Saved & ready");
        assert_eq!(stored.kind, stored_fields::StoredInlineKind::Control);
    }
}
