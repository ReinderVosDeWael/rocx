//! Source authority for the experimental, read-only mixed-weight control.

use std::ops::Range;

use crate::{
    Diagnostic, Result, Rule, RunFormat,
    editor::{BodyBlock, ImportedInline, ImportedInlineNode, read_run, run_format},
    ooxml::WordParts,
    xml::Content,
};

use super::{
    Check, Children, ImportedDocument, Node, Profile, RUN_IDS, attrs, content, inline_controls,
    sectioned, size_resolver, verify_document_profile,
};

pub const LOCKED_CONTROL_FAMILY: &str = "DejaVu Sans";
const SIZE: i32 = 12 * 64;

pub struct ResolvedLockedWeightFlow {
    pub text: Vec<String>,
    pub control_paragraph: usize,
    pub bold_range: Option<Range<u32>>,
}

pub struct ResolvedFormatWeightFlow {
    pub text: Vec<String>,
    pub weight_paragraph: usize,
    pub bold_range: Option<Range<u32>>,
    pub tracked: bool,
}

pub fn resolve_format_weight_flow(doc: &ImportedDocument) -> Result<ResolvedFormatWeightFlow> {
    let fail = |location: &str, message: String| {
        Diagnostic::new(Rule::UnsupportedProfile, message).at(location)
    };
    // Inheritance and document feature limits are the same as for the
    // locked-control opener. Only ordinary runs are accepted below.
    let profile = Profile::LockedWeightControl;
    let root = doc.package.word(&doc.main)?;
    let body = verify_document_profile(&root, profile)?;
    if body.child("w:sectPr").is_none() {
        return Err(fail(
            "section 0",
            "expected explicit terminal section properties".into(),
        )
        .into());
    }
    sectioned::verify_settings(doc, profile, false, false, false)?;
    let styles = doc.style_part()?;
    let styles = styles.as_ref().map(|(_, root)| root);
    let mut sizes = size_resolver(doc, styles, SIZE, profile)?;
    sizes.verify_default_character_style(styles)?;
    sizes.require_document_face(LOCKED_CONTROL_FAMILY)?;

    let mut text = Vec::new();
    let mut selected = None;
    for (index, raw) in body
        .elements()
        .filter(|node| node.name == "w:p")
        .enumerate()
    {
        let location = format!("body block {index}");
        let error = |message| fail(&location, message);
        let (effective, face) = sizes.paragraph_with_inherited_face(raw, &location)?;
        if effective.default_size != SIZE || face.latin != Some(LOCKED_CONTROL_FAMILY) {
            return Err(error("expected effective 12 pt DejaVu Sans".into()).into());
        }
        let Some(BodyBlock::Paragraph(typed)) = doc.body().get(index) else {
            return Err(error("raw and typed paragraphs differ".into()).into());
        };
        if raw.elements().count() != typed.inline_structure.len() || typed.mark_revision.is_some() {
            return Err(error("raw and typed paragraph contents differ".into()).into());
        }
        let mut paragraph = String::new();
        for (i, (node, typed)) in raw.elements().zip(&typed.inline_structure).enumerate() {
            let at = |message| error(format!("inline {i}: {message}"));
            let ImportedInlineNode::Run(run) = typed else {
                return Err(
                    at("expected an ordinary run in a direct-weight paragraph".into()).into(),
                );
            };
            if node.name != "w:r" {
                return Err(at("expected a direct w:r".into()).into());
            }
            let (stored, bold, tracked) =
                super::final_revisions::direct_weight(node, run).map_err(at)?;
            let start =
                u32::try_from(paragraph.len()).map_err(|_| at("too many scalars".into()))?;
            paragraph.push_str(&stored);
            if let Some(bold) = bold {
                if i == 0 || i + 1 == raw.elements().count() {
                    return Err(
                        at("direct weight requires regular text on both sides".into()).into(),
                    );
                }
                let end =
                    u32::try_from(paragraph.len()).map_err(|_| at("too many scalars".into()))?;
                if selected
                    .replace((index, bold.then_some(start..end), tracked))
                    .is_some()
                {
                    return Err(at("expected only one explicitly weighted run".into()).into());
                }
            }
        }
        text.push(paragraph);
    }
    if doc.body().len() != text.len() {
        return Err(fail("body", "raw and typed paragraphs differ".into()).into());
    }
    let (weight_paragraph, bold_range, tracked) =
        selected.ok_or_else(|| fail("body", "expected one explicitly weighted run".into()))?;
    Ok(ResolvedFormatWeightFlow {
        text,
        weight_paragraph,
        bold_range,
        tracked,
    })
}

pub fn resolve_locked_weight_control_flow(
    doc: &ImportedDocument,
) -> Result<ResolvedLockedWeightFlow> {
    let fail = |location: &str, message: String| {
        Diagnostic::new(Rule::UnsupportedProfile, message).at(location)
    };
    let profile = Profile::LockedWeightControl;
    let root = doc.package.word(&doc.main)?;
    let body = verify_document_profile(&root, profile)?;
    if body.child("w:sectPr").is_none() {
        return Err(fail(
            "section 0",
            "expected explicit terminal section properties".into(),
        )
        .into());
    }
    sectioned::verify_settings(doc, profile, false, false, false)?;
    let styles = doc.style_part()?;
    let styles = styles.as_ref().map(|(_, root)| root);
    let mut sizes = size_resolver(doc, styles, SIZE, profile)?;
    sizes.verify_default_character_style(styles)?;
    sizes.require_document_face(LOCKED_CONTROL_FAMILY)?;

    let paragraphs = body.elements().filter(|node| node.name == "w:p");
    let mut text = Vec::new();
    let mut control = None;
    for (index, raw) in paragraphs.enumerate() {
        let location = format!("body block {index}");
        let error = |message| fail(&location, message);
        let (effective, face) = sizes.paragraph_with_inherited_face(raw, &location)?;
        if effective.default_size != SIZE || face.latin != Some(LOCKED_CONTROL_FAMILY) {
            return Err(error("expected effective 12 pt DejaVu Sans".into()).into());
        }
        let Some(BodyBlock::Paragraph(typed)) = doc.body().get(index) else {
            return Err(error("raw and typed paragraphs differ".into()).into());
        };
        if raw.elements().count() != typed.inline_structure.len() || typed.mark_revision.is_some() {
            return Err(error("raw and typed paragraph contents differ".into()).into());
        }
        let mut paragraph = String::new();
        for (i, (node, typed)) in raw.elements().zip(&typed.inline_structure).enumerate() {
            let at = |message| error(format!("inline {i}: {message}"));
            if node.name == "w:sdt" {
                let cached = inline_controls::locked_single_line_cache(node).map_err(at)?;
                let (stored, bold) = literal_run(cached, Some("cached weight")).map_err(at)?;
                let (format, hidden, opaque) = run_format::inspect(cached);
                let mut items = Vec::new();
                read_run(cached, &mut items, false);
                if !matches!(typed, ImportedInlineNode::Opaque(name) if name == "w:sdt")
                    || format
                        != (RunFormat {
                            bold,
                            ..RunFormat::default()
                        })
                    || hidden.is_some()
                    || opaque
                    || !matches!(&items[..], [ImportedInline::Text(text)] if text == &stored)
                {
                    return Err(at("raw and typed stored control runs differ".into()).into());
                }
                let start =
                    u32::try_from(paragraph.len()).map_err(|_| at("too many scalars".into()))?;
                paragraph.push_str(&stored);
                let end =
                    u32::try_from(paragraph.len()).map_err(|_| at("too many scalars".into()))?;
                if control
                    .replace((index, (bold == Some(true)).then_some(start..end)))
                    .is_some()
                {
                    return Err(
                        at("expected only one inline control in the document".into()).into(),
                    );
                }
            } else {
                let (stored, _) = literal_run(node, None).map_err(at)?;
                if !matches!(typed, ImportedInlineNode::Run(run)
                    if run.format == RunFormat::default()
                        && !run.has_opaque_formatting
                        && run.hidden.is_none()
                        && run.property_revision.is_none()
                        && matches!(&run.items[..], [ImportedInline::Text(text)] if text == &stored))
                {
                    return Err(at("raw and typed regular runs differ".into()).into());
                }
                paragraph.push_str(&stored);
            }
        }
        text.push(paragraph);
    }
    if doc.body().len() != text.len() {
        return Err(fail("body", "raw and typed paragraphs differ".into()).into());
    }
    let (control_paragraph, bold_range) =
        control.ok_or_else(|| fail("body", "expected one locked inline text control".into()))?;
    Ok(ResolvedLockedWeightFlow {
        text,
        control_paragraph,
        bold_range,
    })
}

pub(super) fn verify_paragraph(paragraph: &Node) -> Check {
    let mut regular = false;
    let mut control = false;
    for child in paragraph.elements() {
        match child.name.as_str() {
            "w:r" => regular = true,
            "w:sdt" if regular && !control => {
                regular = false;
                control = true;
            }
            "w:sdt" => return Err("expected one inline control between regular text runs".into()),
            name => return Err(format!("unsupported {name} in locked control profile")),
        }
    }
    if control && !regular {
        return Err("expected a regular text run after the inline control".into());
    }
    Ok(())
}

pub(super) fn literal_run(
    node: &Node,
    weight_label: Option<&str>,
) -> std::result::Result<(String, Option<bool>), String> {
    attrs(node, RUN_IDS)?;
    content(node, Children::Elements)?;
    let mut children = node.elements().peekable();
    let mut bold = None;
    if let Some(props) = children.next_if(|child| child.name == "w:rPr") {
        attrs(props, &[])?;
        content(props, Children::Elements)?;
        let mut properties = props.elements();
        match (properties.next(), properties.next()) {
            (Some(weight), None) if weight_label.is_some() && weight.name == "w:b" => {
                bold = Some(sectioned::on_off_switch(weight, weight_label.unwrap())?);
            }
            (None, None) => (),
            _ if weight_label.is_some() => {
                return Err("weighted run properties may contain only one w:b".into());
            }
            _ => return Err("unsupported regular run formatting in locked control profile".into()),
        }
    }
    let (Some(text), None) = (children.next(), children.next()) else {
        return Err("expected exactly one ordinary w:t in the run".into());
    };
    if text.name != "w:t" {
        return Err("expected exactly one ordinary w:t in the run".into());
    }
    attrs(text, &["xml:space"])?;
    content(text, Children::Text)?;
    let raw: String = text
        .children
        .iter()
        .filter_map(|child| match child {
            Content::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    if raw.is_empty() || !raw.bytes().all(|b| matches!(b, b' '..=b'~')) {
        return Err("expected nonempty printable ASCII run text".into());
    }
    match text.get("xml:space") {
        Some("preserve") => (),
        None | Some("default") if !raw.starts_with(' ') && !raw.ends_with(' ') => (),
        None | Some("default") => {
            return Err("w:t boundary spaces require xml:space=\"preserve\"".into());
        }
        _ => return Err("unsupported w:t xml:space value".into()),
    }
    Ok((raw, bold))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::layout_bridge::tests::hyphenation_document;

    const STYLES: &str = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="DejaVu Sans" w:hAnsi="DejaVu Sans"/>
        </w:rPr></w:rPrDefault></w:docDefaults>"#;
    const CONTROL: &str = "<w:sdt><w:sdtPr><w:lock w:val='sdtLocked'/><w:text/></w:sdtPr>\
        <w:sdtContent><w:r><w:rPr><w:b w:val='1'/></w:rPr><w:t>Afi</w:t></w:r></w:sdtContent></w:sdt>";
    const FLANK: &str = "<w:r><w:t>Q</w:t></w:r>";

    fn check(control: &str, flank: &str, styles: &str) -> Result<ResolvedLockedWeightFlow> {
        let body = format!("<w:body><w:p>{flank}{control}{FLANK}</w:p><w:sectPr/></w:body>");
        resolve_locked_weight_control_flow(&hyphenation_document(&body, styles, ""))
    }

    #[test]
    fn format_weight_never_interprets_nested_or_extra_prior_properties() {
        let check = |weight: &str| {
            let xml = format!("<w:body><w:p>{FLANK}{weight}{FLANK}</w:p><w:sectPr/></w:body>");
            resolve_format_weight_flow(&hyphenation_document(&xml, STYLES, ""))
        };
        let valid = "<w:r><w:rPr><w:b/><w:rPrChange w:id='1' w:author='A'>\
            <w:rPr><w:b w:val='0'/></w:rPr></w:rPrChange></w:rPr><w:t>Afi</w:t></w:r>";
        let tracked = check(valid).unwrap();
        assert_eq!(tracked.bold_range, Some(1..4));
        assert!(tracked.tracked);
        for bad in [
            valid.replace("w:author='A'", ""),
            valid.replace("w:val='0'", "w:val='1'"),
            valid.replace("<w:b w:val='0'/>", "<w:b w:val='0'/><w:i/>"),
            valid.replace("<w:b w:val='0'/>", "<w:rPrChange/>"),
            valid.replace("<w:t>Afi</w:t>", "<w:br/><w:t>Afi</w:t>"),
        ] {
            assert!(check(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn resolves_all_raw_switch_spellings_through_typed_cache_inspection() {
        for (properties, is_bold) in [
            ("<w:b/>", true),
            ("<w:b w:val='true'/>", true),
            ("<w:b w:val='on'/>", true),
            ("<w:b w:val='1'/>", true),
            ("<w:b w:val='false'/>", false),
            ("<w:b w:val='off'/>", false),
            ("<w:b w:val='0'/>", false),
            ("", false),
        ] {
            let source = CONTROL.replace("<w:b w:val='1'/>", properties);
            let flow = check(&source, FLANK, STYLES).unwrap();
            assert_eq!(flow.text, ["QAfiQ"]);
            assert_eq!(flow.bold_range, is_bold.then_some(1..4));
        }
    }

    #[test]
    fn rejects_malformed_cache_metadata_and_surrounding_format() {
        for (old, new, expected) in [
            ("'sdtLocked'", "'unlocked'", "expected an sdtLocked"),
            (
                "<w:text/>",
                "<w:text w:multiLine='1'/>",
                "expected an sdtLocked",
            ),
            ("<w:text/>", "<w:dropDownList/>", "expected an sdtLocked"),
            (
                "<w:text/>",
                "<w:text/><w:dataBinding/>",
                "unsupported inline control property",
            ),
            (
                "<w:text/>",
                "<w:text/><w:showingPlcHdr/>",
                "unsupported inline control property",
            ),
            ("w:val='1'", "w:val='maybe'", "unreadable cached weight w:b"),
            ("<w:b w:val='1'/>", "<w:b/><w:b/>", "only one w:b"),
            ("<w:b w:val='1'/>", "<w:bCs/>", "only one w:b"),
            ("<w:b w:val='1'/>", "<w:i/>", "only one w:b"),
            (
                "<w:b w:val='1'/>",
                "<w:rStyle w:val='Emphasis'/>",
                "only one w:b",
            ),
            (
                "<w:b w:val='1'/>",
                "<w:b><w:r/></w:b>",
                "unsupported content",
            ),
            (
                "<w:t>Afi</w:t>",
                "<w:t>Afi</w:t><w:t>Extra</w:t>",
                "exactly one ordinary w:t",
            ),
            ("Afi", "é", "printable ASCII"),
            ("Afi", "", "printable ASCII"),
            ("Afi", "A&#9;fi", "printable ASCII"),
            ("Afi", " Afi", "xml:space"),
            (
                "</w:sdtContent>",
                "<w:r><w:t>Second</w:t></w:r></w:sdtContent>",
                "one cached text run",
            ),
        ] {
            let source = CONTROL.replace(old, new);
            let error = check(&source, FLANK, STYLES).err().unwrap().to_string();
            assert!(
                error.contains(expected) && error.contains("body block 0: inline 1"),
                "{error}"
            );
        }
        for flank in [
            "<w:r><w:rPr><w:b/></w:rPr><w:t>A</w:t></w:r>",
            "<w:r><w:rPr><w:rFonts w:ascii='Wrong' w:hAnsi='Wrong'/></w:rPr><w:t>A</w:t></w:r>",
            "<w:r><w:tab/></w:r>",
            "<w:r><w:br/></w:r>",
            "",
        ] {
            assert!(check(CONTROL, flank, STYLES).is_err());
        }
        for styles in [
            STYLES.replace("DejaVu Sans", "Wrong"),
            STYLES.replace("w:hAnsi=", "w:hAnsiTheme="),
            STYLES.replace("</w:rPr>", "<w:b/></w:rPr>"),
            STYLES.replace("</w:rPr>", "<w:sz w:val='23'/></w:rPr>"),
            format!(
                "{STYLES}<w:style w:type='character' w:default='1' w:styleId='Default'><w:rPr><w:b/></w:rPr></w:style>"
            ),
        ] {
            assert!(check(CONTROL, FLANK, &styles).is_err());
        }
    }
}
