//! Source authority for the experimental, read-only mixed-weight control.

use std::ops::Range;

use crate::{
    Diagnostic, Result, Rule, RunFormat,
    editor::{
        BodyBlock, ImportedInline, ImportedInlineNode, ImportedRevision, read_run, run_format,
    },
    ooxml::WordParts,
    xml::Content,
};

use super::{
    Check, Children, ImportedDocument, LatinLanguage, Node, Profile, RUN_IDS,
    ResolvedParagraphSpacing, attrs, content, inline_controls, sectioned, size_resolver,
    verify_document_profile,
};

pub const LOCKED_CONTROL_FAMILY: &str = "DejaVu Sans";
const SIZE: i32 = 12 * 64;

pub struct ResolvedLockedWeightFlow {
    pub text: Vec<String>,
    pub control_paragraph: usize,
    pub bold_range: Option<Range<u32>>,
    pub revision_paragraphs: Vec<usize>,
    pub spacing: Vec<ResolvedParagraphSpacing>,
    pub languages: Vec<Option<LatinLanguage>>,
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
    let profile = Profile::FormatWeight;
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
    let theme = super::theme::MinorLatin::new(doc, &doc.main);
    sizes.require_pinned_document_face(LOCKED_CONTROL_FAMILY, &theme, "locked control")?;

    let paragraphs = body.elements().filter(|node| node.name == "w:p");
    let mut text = Vec::new();
    let mut control = None;
    let mut revision_paragraphs = Vec::new();
    let mut spacing = Vec::new();
    let mut languages = Vec::new();
    let mut saw_move = false;
    for (index, raw) in paragraphs.enumerate() {
        let location = format!("body block {index}");
        let error = |message| fail(&location, message);
        let (effective, face, inherited_spacing) =
            sizes.guarded_inherited_paragraph(raw, &location)?;
        if face.minor_theme_latin {
            face.require_pinned_theme_face(LOCKED_CONTROL_FAMILY, &theme, "locked control")
                .map_err(error)?;
        }
        if effective.default_size != SIZE
            || (!face.minor_theme_latin && face.latin != Some(LOCKED_CONTROL_FAMILY))
        {
            return Err(error("expected effective 12 pt DejaVu Sans".into()).into());
        }
        let Some(BodyBlock::Paragraph(typed)) = doc.body().get(index) else {
            return Err(error("raw and typed paragraphs differ".into()).into());
        };
        if raw.elements().count() != typed.inline_structure.len() || typed.mark_revision.is_some() {
            return Err(error("raw and typed paragraph contents differ".into()).into());
        }
        let mut paragraph = String::new();
        let mut has_revision = false;
        let mut move_from = None;
        let mut move_to = None;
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
            } else if matches!(
                node.name.as_str(),
                "w:ins" | "w:del" | "w:moveFrom" | "w:moveTo"
            ) {
                let ImportedInlineNode::Revision(revision) = typed else {
                    return Err(at("raw and typed revisions differ".into()).into());
                };
                project_revision(node, revision, &mut paragraph).map_err(at)?;
                has_revision = true;
                let slot = match node.name.as_str() {
                    "w:moveFrom" => Some(&mut move_from),
                    "w:moveTo" => Some(&mut move_to),
                    _ => None,
                };
                if let Some(slot) = slot
                    && slot.replace(&revision.anchor).is_some()
                {
                    return Err(
                        at("expected one source and destination for the move".into()).into(),
                    );
                }
            } else if is_move_marker(node) {
                if !matches!(typed, ImportedInlineNode::Opaque(name) if name == node.name.as_str())
                {
                    return Err(at("raw and typed move markers differ".into()).into());
                }
            } else {
                paragraph.push_str(&regular_run(node, typed, "w:t").map_err(at)?);
            }
        }
        if move_from.is_some() || move_to.is_some() {
            let (Some(from), Some(to)) = (move_from, move_to) else {
                return Err(error("expected a paired move within one paragraph".into()).into());
            };
            if saw_move {
                return Err(
                    error("expected at most one paired move in the document".into()).into(),
                );
            }
            crate::editor::revisions::verify_layout_move(doc, body, from, to)
                .map_err(|cause| error(cause.to_string()))?;
            saw_move = true;
        }
        if has_revision {
            revision_paragraphs.push(index);
        }
        text.push(paragraph);
        spacing.push(inherited_spacing);
        languages.push(effective.language);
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
        revision_paragraphs,
        spacing,
        languages,
    })
}

pub(super) fn verify_paragraph(paragraph: &Node) -> Check {
    let mut regular = false;
    let mut control = false;
    let mut revision = false;
    let mut move_range = false;
    let mut children = paragraph.elements();
    while let Some(child) = children.next() {
        match child.name.as_str() {
            "w:r" => regular = true,
            "w:sdt" if revision || move_range => {
                return Err(
                    "text revisions, moves and locked controls require separate paragraphs".into(),
                );
            }
            "w:sdt" if regular && !control => {
                control = true;
            }
            "w:sdt" => return Err("expected one inline control after regular text".into()),
            "w:ins" | "w:del" if !control && !move_range => {
                super::final_revisions::verify_shape(child)?;
                revision = true;
            }
            "w:ins" | "w:del" => {
                return Err(
                    "text revisions, moves and locked controls require separate paragraphs".into(),
                );
            }
            "w:moveFromRangeStart" | "w:moveToRangeStart" if !control && !revision => {
                let (wrapper, end) = if child.name == "w:moveFromRangeStart" {
                    ("w:moveFrom", "w:moveFromRangeEnd")
                } else {
                    ("w:moveTo", "w:moveToRangeEnd")
                };
                let (Some(leg), Some(last)) = (children.next(), children.next()) else {
                    return Err("expected contiguous move start, wrapper and end".into());
                };
                if leg.name != wrapper || last.name != end {
                    return Err("expected contiguous move start, wrapper and end".into());
                }
                content(child, Children::Empty)?;
                content(last, Children::Empty)?;
                super::final_revisions::verify_shape(leg)?;
                move_range = true;
            }
            name => return Err(format!("unsupported {name} in locked control profile")),
        }
    }
    Ok(())
}

fn is_move_marker(node: &Node) -> bool {
    matches!(
        node.name.as_str(),
        "w:moveFromRangeStart" | "w:moveFromRangeEnd" | "w:moveToRangeStart" | "w:moveToRangeEnd"
    )
}

fn project_revision(
    node: &Node,
    revision: &ImportedRevision,
    paragraph: &mut String,
) -> std::result::Result<(), String> {
    let (kind, tag, show) = match node.name.as_str() {
        "w:ins" => ("insertion", "w:t", true),
        "w:del" => ("deletion", "w:delText", false),
        "w:moveFrom" => ("moveSource", "w:t", false),
        "w:moveTo" => ("moveDestination", "w:t", true),
        _ => return Err("unsupported final-text revision".into()),
    };
    if revision.kind != kind
        || revision.id.as_deref() != node.get("w:id")
        || revision.author.as_deref() != node.get("w:author")
        || revision.date.as_deref() != node.get("w:date")
        || revision.children.len() != node.elements().count()
    {
        return Err("raw and typed text revisions differ".into());
    }
    for (raw, typed) in node.elements().zip(&revision.children) {
        let stored = regular_run(raw, typed, tag)?;
        if show {
            paragraph.push_str(&stored);
        }
    }
    Ok(())
}

fn regular_run(
    node: &Node,
    typed: &ImportedInlineNode,
    text_tag: &str,
) -> std::result::Result<String, String> {
    let (stored, _) = literal_run_with_tag(node, None, text_tag)?;
    if !matches!(typed, ImportedInlineNode::Run(run)
        if run.format == RunFormat::default()
            && !run.has_opaque_formatting
            && run.hidden.is_none()
            && run.property_revision.is_none()
            && matches!(&run.items[..], [ImportedInline::Text(text)] if text == &stored))
    {
        return Err("raw and typed regular runs differ".into());
    }
    Ok(stored)
}

pub(super) fn literal_run(
    node: &Node,
    weight_label: Option<&str>,
) -> std::result::Result<(String, Option<bool>), String> {
    literal_run_with_tag(node, weight_label, "w:t")
}

fn literal_run_with_tag(
    node: &Node,
    weight_label: Option<&str>,
    text_tag: &str,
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
        return Err(format!(
            "expected exactly one ordinary {text_tag} in the run"
        ));
    };
    if text.name != text_tag {
        return Err(format!(
            "expected exactly one ordinary {text_tag} in the run"
        ));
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
            return Err(format!(
                "{text_tag} boundary spaces require xml:space=\"preserve\""
            ));
        }
        _ => return Err(format!("unsupported {text_tag} xml:space value")),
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
    fn inherited_english_carries_the_explicit_language_without_authorizing_direct_routing() {
        let styles = STYLES.replace(
            "</w:rPr>",
            "<w:lang w:val='en-US' w:eastAsia='en-US' w:bidi='ar-SA'/></w:rPr>",
        );
        let flow = check(CONTROL, FLANK, &styles).unwrap();
        assert_eq!(flow.languages, [Some(LatinLanguage::EnUs)]);
        assert!(check(CONTROL, FLANK, &styles.replace("en-US", "de-DE")).is_err());
        assert!(
            check(
                CONTROL,
                "<w:r><w:rPr><w:rtl/></w:rPr><w:t>Q</w:t></w:r>",
                &styles
            )
            .is_err()
        );
    }

    #[test]
    fn inherited_complex_size_cannot_change_the_ascii_cache_or_authorize_a_theme() {
        let with_complex_size =
            |value| STYLES.replace("</w:rPr>", &format!("<w:szCs w:val='{value}'/></w:rPr>"));
        let baseline = check(CONTROL, FLANK, STYLES).unwrap();
        let styles = with_complex_size(40);
        let sized = check(CONTROL, FLANK, &styles).unwrap();
        assert_eq!(sized.text, baseline.text);
        assert_eq!(sized.bold_range, baseline.bold_range);
        assert_eq!(sized.spacing, baseline.spacing);
        assert!(check(CONTROL, FLANK, &with_complex_size(0)).is_err());
        let theme = styles.replace(
            "w:ascii=\"DejaVu Sans\" w:hAnsi=\"DejaVu Sans\"",
            "w:asciiTheme=\"minorHAnsi\" w:hAnsiTheme=\"minorHAnsi\"",
        );
        assert!(check(CONTROL, FLANK, &theme).is_err());
        assert!(
            check(
                CONTROL,
                "<w:r><w:rPr><w:cs/></w:rPr><w:t>Q</w:t></w:r>",
                &styles
            )
            .is_err()
        );
    }

    #[test]
    fn locked_spacing_is_inherited_and_does_not_expand_the_format_revision_profile() {
        let inherited = |rule| {
            STYLES.replace(
            "</w:docDefaults>",
            &format!("<w:pPrDefault><w:pPr><w:spacing w:after='200' w:line='276' w:lineRule='{rule}'/></w:pPr></w:pPrDefault></w:docDefaults>"),
        )
        };
        let styles = inherited("auto");
        let flow = check(CONTROL, FLANK, &styles).unwrap();
        assert_eq!(
            flow.spacing,
            [ResolvedParagraphSpacing {
                before_twips: None,
                after_twips: Some(200),
                line: Some(super::super::ResolvedLineSpacing::Auto(276)),
            }]
        );
        assert!(check(CONTROL, FLANK, &inherited("exact")).is_err());
        assert!(
            check(
                CONTROL,
                "<w:pPr><w:spacing w:after='200'/></w:pPr>",
                &styles
            )
            .is_err()
        );
        let body = format!(
            "<w:body><w:p>{FLANK}<w:r><w:rPr><w:b/></w:rPr><w:t>Bold</w:t></w:r>{FLANK}</w:p><w:sectPr/></w:body>"
        );
        assert!(resolve_format_weight_flow(&hyphenation_document(&body, STYLES, "")).is_ok());
        assert!(resolve_format_weight_flow(&hyphenation_document(&body, &styles, "")).is_err());
    }

    #[test]
    fn final_view_requires_a_matched_direct_move_and_keeps_only_its_destination() {
        let date = "2026-11-19T00:00:00Z";
        let leg = |name, range, id| {
            format!(
                "<w:{name}RangeStart w:id='{range}' w:name='Move' w:author='A' w:date='{date}'/>\
            <w:{name} w:id='{id}' w:author='A' w:date='{date}'><w:r><w:t>moved</w:t></w:r></w:{name}>\
            <w:{name}RangeEnd w:id='{range}'/>"
            )
        };
        let from = leg("moveFrom", 3, 4);
        let to = leg("moveTo", 5, 6);
        let open = |parts| {
            let body = format!("<w:body><w:p>{FLANK}{CONTROL}</w:p>{parts}<w:sectPr/></w:body>");
            resolve_locked_weight_control_flow(&hyphenation_document(&body, STYLES, ""))
        };
        let flow = open(format!("<w:p>{from}{FLANK}{to}</w:p>")).unwrap();
        assert_eq!(flow.text, ["QAfi", "Qmoved"]);
        assert_eq!(flow.revision_paragraphs, [1]);
        for changed in [
            to.replace("w:name='Move'", "w:name='Other'"),
            to.replace(">moved<", ">wrong<"),
            to.replace("w:id='6'", "w:id='4'"),
            to.replace("w:moveToRangeEnd", "w:moveFromRangeEnd"),
            to.replace("w:moveToRangeEnd w:id='5'", "w:moveToRangeEnd w:id='7'"),
            String::new(),
        ] {
            assert!(
                open(format!("<w:p>{from}{FLANK}{changed}</w:p>")).is_err(),
                "{changed}"
            );
        }
        assert!(open(format!("<w:p>{from}</w:p><w:p>{to}</w:p>")).is_err());
    }

    #[test]
    fn final_text_projection_rejects_rich_revisions_and_same_paragraph_controls() {
        let inserted = "<w:ins w:id='1' w:author='A'><w:r><w:t>x</w:t></w:r></w:ins>";
        for (tracked, next) in [
            (inserted.to_owned(), CONTROL.to_owned()),
            (format!("{CONTROL}{inserted}"), String::new()),
            (
                inserted.replace("<w:t>x", "<w:rPr><w:b/></w:rPr><w:t>x"),
                String::new(),
            ),
            (inserted.replace("w:author='A'", ""), String::new()),
            (inserted.replace(">x<", ">é<"), String::new()),
            (inserted.replace("w:ins", "w:moveTo"), String::new()),
        ] {
            assert!(check(&format!("{tracked}{next}"), FLANK, STYLES).is_err());
            let body = format!(
                "<w:body><w:p>{FLANK}{CONTROL}</w:p><w:p>{tracked}{next}</w:p><w:sectPr/></w:body>"
            );
            assert!(
                resolve_locked_weight_control_flow(&hyphenation_document(&body, STYLES, ""))
                    .is_err(),
                "{body}"
            );
        }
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
