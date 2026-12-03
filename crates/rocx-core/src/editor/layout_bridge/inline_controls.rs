//! Direct unbound plain-text and drop-down controls with package-stored content only.
use std::collections::BTreeSet;

use super::{
    Check, Children, Node, Profile, attrs, content, run, stored_fields, unique_properties,
};
use crate::xml::Content;

pub(super) fn verify_shape(control: &Node) -> Check {
    let (_, payload, dropdown, multiline) = properties(control)?;
    if multiline {
        return verify_multiline_text(payload);
    }
    stored_fields::verify_plain_text(payload)?;
    if stored_fields::text_parts(payload).any(|part| part.chars().any(char::is_control)) {
        return Err("unsupported control character in stored inline text".into());
    }
    if let Some(list) = dropdown {
        verify_selection(list, payload)?;
    }
    Ok(())
}

pub(super) fn locked_single_line_cache(control: &Node) -> Result<&Node, String> {
    let (props, payload, dropdown, multiline) = properties(control)?;
    if dropdown.is_some()
        || multiline
        || !props
            .child("w:lock")
            .is_some_and(|lock| lock.get("w:val") == Some("sdtLocked"))
    {
        return Err("expected an sdtLocked single-line plain-text control".into());
    }
    let mut runs = payload.elements();
    match (runs.next(), runs.next()) {
        (Some(run), None) if run.name == "w:r" => Ok(run),
        _ => Err("expected one cached text run".into()),
    }
}

fn properties(control: &Node) -> Result<(&Node, &Node, Option<&Node>, bool), String> {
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
    let mut multiline = false;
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
            "w:lock" => {
                attrs(prop, &["w:val"])?;
                if !matches!(
                    prop.get("w:val"),
                    Some("unlocked" | "sdtLocked" | "contentLocked" | "sdtContentLocked")
                ) {
                    return Err("unsupported inline control lock value".into());
                }
            }
            "w:text" => {
                attrs(prop, &["w:multiLine"])?;
                multiline = match prop.get("w:multiLine") {
                    None | Some("0" | "off" | "false") => false,
                    Some("1" | "on" | "true") => true,
                    _ => return Err("unsupported inline text control w:multiLine value".into()),
                };
            }
            "w:dropDownList" => continue,
            _ => return Err(format!("unsupported inline control property {}", prop.name)),
        }
        content(prop, Children::Empty)?;
    }
    attrs(payload, &[])?;
    content(payload, Children::Elements)?;
    Ok((props, payload, dropdown, multiline))
}

fn verify_multiline_text(payload: &Node) -> Check {
    let mut children = payload.elements();
    let (Some(result), None) = (children.next(), children.next()) else {
        return Err("multiline control requires one unformatted text run".into());
    };
    if result.name != "w:r" {
        return Err("multiline control requires one unformatted text run".into());
    }
    let mut has_text = false;
    for leaf in result.elements() {
        match leaf.name.as_str() {
            "w:t" => {
                for child in &leaf.children {
                    if let Content::Text(text) = child {
                        if text.chars().any(char::is_control) {
                            return Err(
                                "unsupported control character in multiline control w:t".into()
                            );
                        }
                        has_text |= !text.is_empty();
                    }
                }
            }
            "w:br"
                if matches!(leaf.get("w:type"), None | Some("textWrapping"))
                    && matches!(leaf.get("w:clear"), None | Some("none")) => {}
            _ => {
                return Err(format!(
                    "multiline control only supports unformatted text and ordinary line breaks (found {})",
                    leaf.name
                ));
            }
        }
    }
    run(result, Profile::Plain)?;
    if !has_text {
        return Err("expected nonempty stored text in multiline control".into());
    }
    Ok(())
}

pub(super) fn stored_text(control: &Node) -> String {
    let payload = control
        .child("w:sdtContent")
        .expect("guarded inline control");
    let mut text = String::new();
    for leaf in payload.elements().flat_map(Node::elements) {
        // The guard only admits w:br in the explicit multiline form.
        if leaf.name == "w:br" {
            text.push('\n');
        } else {
            for child in &leaf.children {
                if let Content::Text(part) = child {
                    text.push_str(part);
                }
            }
        }
    }
    text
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
    fn require_direct_unbound_plain_text_without_placeholders() {
        let text = "<w:r><w:t>Stored</w:t></w:r>";
        assert!(check("<w:alias w:val='Note'/><w:tag w:val='key'/><w:text/>", text).is_ok());
        for props in [
            "",
            "<w:richText/>",
            "<w:text w:multiLine='maybe'/>",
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
    fn multiline_control_requires_one_unformatted_run_with_ordinary_line_breaks() {
        let ordinary = "<w:r><w:t>first</w:t><w:br/><w:t>second</w:t></w:r>";
        for lock in ["unlocked", "sdtLocked", "contentLocked", "sdtContentLocked"] {
            assert!(
                check(
                    &format!("<w:lock w:val='{lock}'/><w:text w:multiLine='1'/>"),
                    ordinary
                )
                .is_ok()
            );
        }
        for props in [
            "<w:text w:multiLine='0'/>",
            "<w:text w:multiLine='1'/><w:lock w:val='other'/>",
            "<w:text w:multiLine='1'/><w:richText/>",
            "<w:text w:multiLine='1'/><w:dataBinding/>",
            "<w:text w:multiLine='1'/><w:showingPlcHdr/>",
        ] {
            assert!(check(props, ordinary).is_err(), "{props}");
        }
        let multi = "<w:text w:multiLine='true'/>";
        for payload in [
            ordinary.replace("<w:br/>", "<w:br w:type='page'/>"),
            ordinary.replace("<w:br/>", "<w:br w:type='column'/>"),
            ordinary.replace("<w:br/>", "<w:br w:clear='all'/>"),
            ordinary.replace("<w:br/>", "<w:tab/>"),
            ordinary.replace("<w:br/>", "<w:cr/>"),
            ordinary.replace("first", "first&#10;"),
            ordinary.replace("<w:r>", "<w:r><w:rPr><w:b/></w:rPr>"),
            ordinary.replace("<w:br/>", "<w:ins/>"),
            format!("{ordinary}{ordinary}"),
            "<w:r><w:br/></w:r>".into(),
        ] {
            assert!(check(multi, &payload).is_err(), "{payload}");
        }
        assert!(
            check(
                multi,
                &ordinary.replace("<w:br/>", "<w:br w:type='textWrapping' w:clear='none'/>")
            )
            .is_ok()
        );
        assert!(check("<w:text/>", "<w:r><w:t>first&#10;second</w:t></w:r>").is_err());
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

    #[test]
    fn authored_multiline_control_projects_the_break_in_source_order() {
        use crate::editor::ImportedDocument;
        use crate::ooxml::WordParts;
        use crate::{
            ContentControlProperties, ContentControlText, Document, InlineContentControl,
            Paragraph, Section, TextRun,
        };
        use futures_executor::block_on;

        let control =
            InlineContentControl::new(vec![TextRun::new("first line\nsecond line").into()])
                .with_properties(
                    ContentControlProperties::default()
                        .with_tag("plain-review")
                        .with_text(ContentControlText::Plain {
                            multi_line: Some(true),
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
            super::super::verify_document_profile(&root, Profile::SectionedTableFlow).unwrap();
        let paragraphs = stored_fields::collect(body);
        assert_eq!(paragraphs[0].len(), 1);
        let stored = &paragraphs[0][0];
        assert_eq!(stored.inline_index, 1);
        assert_eq!(stored.kind, stored_fields::StoredInlineKind::Control);
        assert_eq!(stored.text, "first line\nsecond line");
    }
}
