//! Guarded direct list labels for the sectioned profile, not effective numbering.
use std::collections::BTreeMap;

use super::{
    Children, IGNORABLE, ImportedDocument, Node, Profile, attrs, content, missing_body,
    paragraph_properties, unique_properties,
};
use crate::{
    Diagnostic, NumberingAlignment, NumberingReference, NumberingSuffix, Result, Rule,
    editor::{
        BodyBlock, ImportedNumberingLevel,
        resource_fields::{Part, id, unsigned_decimal},
    },
    ooxml::WordParts,
};

/// Value format for a guarded single-level numbering definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListLabelFormat {
    Decimal,
    UpperRoman,
    LowerRoman,
}

/// The concrete sequence and geometry of a supported direct list item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectListSpec {
    pub format: ListLabelFormat,
    pub num_id: u32,
    pub start: u32,
    pub left_twips: i32,
    pub hanging_twips: i32,
}

type Check<T> = std::result::Result<T, String>;

pub(super) fn level_zero_reference(reference: Option<NumberingReference>) -> Check<u32> {
    match reference {
        Some(NumberingReference { id, level: 0, .. }) if id > 0 => Ok(id),
        _ => Err("direct numbering requires explicit level zero and a positive numId".into()),
    }
}

/// Read one slot per original direct body block (excluding terminal section
/// properties). Non-paragraph blocks and unnumbered paragraphs yield `None`;
/// nested paragraphs and other stories are not inspected. Pair with
/// [`super::resolve_sectioned_font_sizes`] for the complete raw body and style guard.
pub fn direct_list_specs(doc: &ImportedDocument) -> Result<Vec<Option<DirectListSpec>>> {
    let mut references = Vec::with_capacity(doc.body().len());
    for (index, block) in doc.body().iter().enumerate() {
        let reference = if let BodyBlock::Paragraph(paragraph) = block {
            doc.paragraph_numbering(&paragraph.anchor)?
                .map(|r| level_zero_reference(Some(r)))
                .transpose()
                .map_err(|message| body_error(index, message))?
        } else {
            None
        };
        references.push(reference);
    }
    if references.iter().all(Option::is_none) {
        return Ok(vec![None; references.len()]);
    }

    let (_, numbering) = Part::Numbers
        .load(&doc.package, &doc.main)?
        .ok_or_else(|| unsupported("numbering", "missing relationship-selected numbering part"))?;
    let catalog = doc.numbering_catalog()?;
    let raw = RawCatalog::read(&numbering).map_err(|message| unsupported("numbering", message))?;
    let instances: BTreeMap<_, _> = catalog.instances.iter().map(|i| (i.num_id, i)).collect();
    let abstracts: BTreeMap<_, _> = catalog
        .abstracts
        .iter()
        .map(|a| (a.abstract_id, a))
        .collect();
    let resolve = |num_id| {
        let instance = instances.get(&num_id).ok_or("missing numbering instance")?;
        if !instance.level_overrides.is_empty()
            || !instance.start_overrides.is_empty()
            || !instance.style_ids.is_empty()
        {
            return Err("numbering overrides and style links are unsupported".into());
        }
        raw.verify_instance(num_id)?;
        let abstract_num = abstracts
            .get(&instance.abstract_id)
            .ok_or("missing abstract numbering definition")?;
        if abstract_num.style_link.is_some() || abstract_num.num_style_link.is_some() {
            return Err("numbering style links are unsupported".into());
        }
        let [level] = abstract_num.levels.as_slice() else {
            return Err("expected exactly one numbering level".into());
        };
        read_spec(num_id, level, raw.level(instance.abstract_id)?)
    };

    let root = doc.package.word(&doc.main)?;
    let body = root.child("w:body").ok_or_else(missing_body)?;
    let mut specs = BTreeMap::new();
    references
        .into_iter()
        .zip(body.elements().filter(|n| n.name != "w:sectPr"))
        .enumerate()
        .map(|(index, (reference, paragraph))| {
            let Some(num_id) = reference else {
                return Ok(None);
            };
            let error = |message| body_error(index, message);
            let spec = match specs.entry(num_id) {
                std::collections::btree_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    *entry.insert(resolve(num_id).map_err(error)?)
                }
            };
            verify_body_properties(paragraph, spec).map_err(error)?;
            Ok(Some(spec))
        })
        .collect()
}

fn unsupported(location: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Rule::UnsupportedProfile, message).at(location)
}

fn body_error(index: usize, message: String) -> Diagnostic {
    unsupported(&format!("body block {index}"), message)
}

// Resolve only referenced definitions, but reject root markup that could hide
// another definition. The typed catalog checks identities and duplicates.
#[derive(Default)]
struct RawCatalog<'a> {
    instances: BTreeMap<u32, &'a Node>,
    abstracts: BTreeMap<u32, &'a Node>,
}

impl<'a> RawCatalog<'a> {
    fn read(root: &'a Node) -> Check<Self> {
        attrs(root, &[IGNORABLE])?;
        content(root, Children::Elements)?;
        let mut catalog = Self::default();
        for child in root.elements() {
            let (key, entries) = match child.name.as_str() {
                "w:num" => ("w:numId", &mut catalog.instances),
                "w:abstractNum" => ("w:abstractNumId", &mut catalog.abstracts),
                "w:numPicBullet" | "w:numIdMacAtCleanup" => continue,
                _ => return Err(format!("unsupported {} in w:numbering", child.name)),
            };
            entries.insert(id(child, key).map_err(|e| e.to_string())?, child);
        }
        Ok(catalog)
    }

    fn verify_instance(&self, num_id: u32) -> Check<()> {
        let node = self.instances.get(&num_id).ok_or("missing raw w:num")?;
        attrs(node, &["w:numId"])?;
        content(node, Children::Elements)?;
        let mut children = node.elements();
        if !matches!(children.next(), Some(n) if n.name == "w:abstractNumId")
            || children.next().is_some()
        {
            return Err("expected only w:abstractNumId in w:num (no overrides)".into());
        }
        Ok(())
    }

    fn level(&self, abstract_id: u32) -> Check<&'a Node> {
        let node = self
            .abstracts
            .get(&abstract_id)
            .ok_or("missing raw w:abstractNum")?;
        attrs(node, &["w:abstractNumId"])?;
        content(node, Children::Elements)?;
        unique_properties(node)?;
        for child in node.elements() {
            match child.name.as_str() {
                "w:lvl" => (),
                // These properties only identify a numbering template or
                // control its presentation in a producer's list UI.
                "w:nsid" | "w:tmpl" | "w:name" | "w:multiLevelType" => {
                    attrs(child, &["w:val"])?;
                    content(child, Children::Empty)?;
                    if child.get("w:val").is_none()
                        || child.name == "w:multiLevelType"
                            && child.get("w:val") != Some("singleLevel")
                    {
                        return Err(format!("unsupported {} value", child.name));
                    }
                }
                _ => return Err(format!("unsupported {} in w:abstractNum", child.name)),
            }
        }
        node.child("w:lvl").ok_or("missing raw w:lvl".into())
    }
}

fn read_spec(num_id: u32, level: &ImportedNumberingLevel, raw: &Node) -> Check<DirectListSpec> {
    let start = level
        .start
        .filter(|&v| v > 0)
        .ok_or("expected positive w:start")?;
    let format = match level.format.as_deref() {
        Some("decimal") => ListLabelFormat::Decimal,
        Some("upperRoman") => ListLabelFormat::UpperRoman,
        Some("lowerRoman") => ListLabelFormat::LowerRoman,
        _ => return Err("expected an explicit decimal or Roman format".into()),
    };
    if format != ListLabelFormat::Decimal && start > 3999 {
        return Err("Roman list counters must be in 1–3999".into());
    }
    if level.level != 0
        || level.text.as_deref() != Some("%1.")
        || level.alignment != Some(NumberingAlignment::Left)
        || level.suffix != Some(NumberingSuffix::Tab)
    {
        return Err(
            "expected level zero with label template %1., left alignment, and tab suffix".into(),
        );
    }
    // The typed level omits the numbering-only "num" tab and can omit active
    // attributes on paragraph properties. Check the full selected level shape.
    attrs(raw, &["w:ilvl"])?;
    content(raw, Children::Elements)?;
    unique_properties(raw)?;
    for child in raw.elements() {
        match child.name.as_str() {
            // The typed reader already checks these required scalar leaves.
            "w:start" | "w:numFmt" | "w:lvlText" | "w:lvlJc" | "w:suff" | "w:pPr" => (),
            "w:rPr" => {
                attrs(child, &[])?;
                content(child, Children::Empty)?;
            }
            _ => return Err(format!("unsupported {} in w:lvl", child.name)),
        }
    }
    let props = raw.child("w:pPr").ok_or("missing numbering w:pPr")?;
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    unique_properties(props)?;
    for child in props.elements() {
        if !matches!(child.name.as_str(), "w:ind" | "w:tabs") {
            return Err(format!("unsupported {} in numbering w:pPr", child.name));
        }
    }
    let ind = props.child("w:ind").ok_or("missing numbering w:ind")?;
    attrs(ind, &["w:left", "w:hanging"])?;
    content(ind, Children::Empty)?;
    let twips = |node: &Node, key| {
        node.get(key)
            .and_then(unsigned_decimal)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| format!("expected twip integer {key} in {}", node.name))
    };
    let left_twips = twips(ind, "w:left")?;
    let hanging_twips = twips(ind, "w:hanging")?;
    if hanging_twips == 0 || left_twips < hanging_twips {
        return Err("expected w:left >= w:hanging > 0".into());
    }
    if !level.paragraph_format.as_ref().is_some_and(|format| {
        format.left_indent == Some(f64::from(left_twips) / 20.)
            && format.first_line_indent == Some(-f64::from(hanging_twips) / 20.)
    }) {
        return Err("numbering indents disagree with typed paragraph formatting".into());
    }
    let tabs = props
        .child("w:tabs")
        .ok_or("missing explicit numbering tab")?;
    attrs(tabs, &[])?;
    content(tabs, Children::Elements)?;
    let mut stops = tabs.elements();
    let tab = stops.next().ok_or("missing explicit numbering tab")?;
    if tab.name != "w:tab" || stops.next().is_some() {
        return Err("expected exactly one explicit numbering tab".into());
    }
    attrs(tab, &["w:val", "w:pos", "w:leader"])?;
    content(tab, Children::Empty)?;
    if tab.get("w:val") != Some("num")
        || twips(tab, "w:pos")? != left_twips
        || !matches!(tab.get("w:leader"), None | Some("none"))
    {
        return Err("expected a numbering tab at w:left with no leader".into());
    }
    Ok(DirectListSpec {
        format,
        num_id,
        start,
        left_twips,
        hanging_twips,
    })
}

fn verify_body_properties(paragraph: &Node, spec: DirectListSpec) -> Check<()> {
    let props = paragraph.child("w:pPr").ok_or("missing numbering w:pPr")?;
    if paragraph
        .elements()
        .next()
        .is_none_or(|n| n.name != "w:pPr")
    {
        return Err("misplaced w:pPr".into());
    }
    paragraph_properties(props, Profile::SectionedFontSizes)?;
    if props
        .child("w:jc")
        .is_some_and(|jc| jc.get("w:val") != Some("left"))
    {
        return Err("paragraph alignment conflicts with left-aligned numbering".into());
    }
    if let Some(ind) = props.child("w:ind") {
        let disagrees = |key, value| {
            ind.get(key)
                .is_some_and(|raw| raw.parse::<i32>().ok() != Some(value))
        };
        if ind.get("w:firstLine").is_some()
            || disagrees("w:left", spec.left_twips)
            || disagrees("w:hanging", spec.hanging_twips)
        {
            return Err("paragraph indents conflict with numbering indents".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{opc::PackagePlan, xml::W};

    const NUM_PR: &str = "<w:numPr><w:ilvl w:val='0'/><w:numId w:val='7'/></w:numPr>";
    const LEVEL: &str = "<w:lvl w:ilvl='0'><w:start w:val='3'/><w:numFmt w:val='decimal'/>\
         <w:suff w:val='tab'/><w:lvlText w:val='%1.'/><w:lvlJc w:val='left'/>\
         <w:pPr><w:tabs><w:tab w:val='num' w:pos='600'/></w:tabs>\
         <w:ind w:left='600' w:hanging='300'/></w:pPr></w:lvl>";
    const INSTANCE: &str = "<w:num w:numId='7'><w:abstractNumId w:val='2'/></w:num>";
    const SPEC: DirectListSpec = DirectListSpec {
        format: ListLabelFormat::Decimal,
        num_id: 7,
        start: 3,
        left_twips: 600,
        hanging_twips: 300,
    };

    fn parse(name: &str, children: &str) -> Node {
        Node::parse(format!("<w:{name} xmlns:w='{W}'>{children}</w:{name}>").as_bytes()).unwrap()
    }

    fn main(body: &str) -> Node {
        parse("document", &format!("<w:body>{body}</w:body>"))
    }

    fn paragraph_with(props: &str) -> String {
        format!("<w:p><w:pPr>{props}</w:pPr><w:r><w:t>body</w:t></w:r></w:p>")
    }

    fn catalog(level: &str, instance: &str) -> String {
        format!(
            "<w:abstractNum w:abstractNumId='2'><w:multiLevelType w:val='singleLevel'/>\
             {level}</w:abstractNum>{instance}"
        )
    }

    fn document(body: &str, numbering: Option<&str>) -> ImportedDocument {
        let mut package = ImportedDocument::open(include_bytes!("../../../assets/default.docx"))
            .unwrap()
            .package;
        package.put("word/document.xml", main(body)).unwrap();
        // The conventional part is an orphan. Reading it would fail to find
        // the instances used in these tests.
        package
            .put("word/numbering.xml", parse("numbering", ""))
            .unwrap();
        let path = "word/_rels/document.xml.rels";
        let mut relationships = package.xml(path).unwrap();
        let relationship = relationships
            .elements_mut()
            .find(|n| n.get("Target") == Some("numbering.xml"))
            .unwrap();
        if let Some(numbering) = numbering {
            relationship.set("Target", "relocated-numbering.xml");
            let relocated = "word/relocated-numbering.xml";
            package
                .put(relocated, parse("numbering", numbering))
                .unwrap();
            package
                .content_type(
                    relocated,
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml",
                )
                .unwrap();
        } else {
            relationship.set(
                "Type",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml",
            );
        }
        package.put(path, relationships).unwrap();
        let bytes = PackagePlan::new(package).unwrap().to_bytes().unwrap();
        ImportedDocument::open(&bytes).unwrap()
    }

    #[test]
    fn projects_original_body_slots_and_distinguishes_concrete_ids() {
        let other = NUM_PR.replace("val='7'", "val='8'");
        let nested = NUM_PR.replace("val='7'", "val='99'");
        let body = format!(
            "{}<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl><w:p/>{}{}<w:sectPr/>",
            paragraph_with(NUM_PR),
            paragraph_with(&nested),
            paragraph_with(&other),
            paragraph_with(&format!(
                "{NUM_PR}<w:spacing w:before='10'/><w:ind w:left='600' w:right='8' w:hanging='300'/>\
                 <w:jc w:val='left'/><w:sectPr/>"
            )),
        );
        let shared = format!("{INSTANCE}{}", INSTANCE.replace("numId='7'", "numId='8'"));
        let doc = document(&body, Some(&catalog(LEVEL, &shared)));
        assert_eq!(
            direct_list_specs(&doc).unwrap(),
            [
                Some(SPEC),
                None,
                None,
                Some(DirectListSpec { num_id: 8, ..SPEC }),
                Some(SPEC),
            ]
        );
        let nested_only = format!(
            "<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>",
            paragraph_with(&nested)
        );
        assert_eq!(
            direct_list_specs(&document(&nested_only, None)).unwrap(),
            [None]
        );
        assert!(direct_list_specs(&document(&paragraph_with(NUM_PR), None)).is_err());
    }

    #[test]
    fn only_sectioned_body_accepts_exact_level_zero_reference() {
        use super::super::verify_document_profile;

        let root = main(&paragraph_with(NUM_PR));
        verify_document_profile(&root, Profile::SectionedFontSizes).unwrap();
        for profile in [
            Profile::Plain,
            Profile::Direct,
            Profile::FontSizes,
            Profile::StoryFontSizes,
        ] {
            let error = verify_document_profile(&root, profile)
                .unwrap_err()
                .to_string();
            assert!(error.contains("w:numPr"), "{error}");
        }
        for invalid in [
            NUM_PR.replace("val='0'", "val='1'"),
            NUM_PR.replace("val='7'", "val='0'"),
            NUM_PR.replace("val='7'", "val='bogus'"),
            NUM_PR.replace(" w:val='7'", " w:val='7' w:extra='1'"),
            NUM_PR.replace("<w:ilvl w:val='0'/>", ""),
            NUM_PR.replace(
                "<w:ilvl w:val='0'/>",
                "<w:ilvl w:val='0'/><w:ilvl w:val='0'/>",
            ),
            NUM_PR.replace("</w:numPr>", "<w:ins/></w:numPr>"),
            format!("{NUM_PR}{NUM_PR}"),
            "<w:numPr><w:numId w:val='7'/><w:ilvl w:val='0'/></w:numPr>".into(),
        ] {
            let root = main(&paragraph_with(&invalid));
            assert!(
                verify_document_profile(&root, Profile::SectionedFontSizes).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn rejects_selected_level_semantics_missing_or_hidden_in_typed_view() {
        let body = paragraph_with(NUM_PR);
        let check = |markup: &str, expected| {
            let error = direct_list_specs(&document(&body, Some(markup)))
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected), "{markup}: {error}");
        };
        for (from, to, expected) in [
            ("<w:start w:val='3'/>", "", "positive w:start"),
            (
                "<w:start w:val='3'/>",
                "<w:start w:val='0'/>",
                "positive w:start",
            ),
            ("val='decimal'", "val='bullet'", "explicit decimal or Roman"),
            ("val='%1.'", "val='%1)'", "label template %1."),
            ("<w:suff w:val='tab'/>", "", "tab suffix"),
            ("val='left'", "val='right'", "left alignment"),
            (
                "<w:tabs><w:tab w:val='num' w:pos='600'/></w:tabs>",
                "",
                "explicit numbering tab",
            ),
            ("w:pos='600'", "w:pos='610'", "at w:left"),
            ("w:val='num'", "w:val='left'", "numbering tab at w:left"),
            ("w:pos='600'", "w:pos='600' w:leader='dot'", "no leader"),
            (
                "</w:tabs>",
                "<w:tab w:val='num' w:pos='600'/></w:tabs>",
                "exactly one",
            ),
            (
                "w:hanging='300'",
                "w:hanging='0'",
                "w:left >= w:hanging > 0",
            ),
            (
                "w:hanging='300'",
                "w:hanging='601'",
                "w:left >= w:hanging > 0",
            ),
            (
                "w:hanging='300'",
                "w:hanging='300' w:leftChars='120'",
                "w:leftChars",
            ),
            ("</w:pPr>", "<w:keepNext/></w:pPr>", "w:keepNext"),
            (
                "</w:lvl>",
                "<w:rPr><w:b/></w:rPr></w:lvl>",
                "content in w:rPr",
            ),
            (
                "</w:lvl>",
                "<w:lvlRestart w:val='0'/></w:lvl>",
                "w:lvlRestart",
            ),
        ] {
            check(&catalog(&LEVEL.replace(from, to), INSTANCE), expected);
        }
        let base = catalog(LEVEL, INSTANCE);
        check(
            &base.replace("singleLevel", "multilevel"),
            "w:multiLevelType",
        );
        check(
            &base.replace("<w:lvl ", "<w:numStyleLink w:val='Style'/><w:lvl "),
            "style links",
        );
        check(
            &base.replace("</w:num>", "<w:lvlOverride w:ilvl='0'/></w:num>"),
            "no overrides",
        );
        check(
            &base.replace(
                "</w:num>",
                "<w:lvlOverride w:ilvl='0'><w:startOverride w:val='2'/></w:lvlOverride></w:num>",
            ),
            "overrides",
        );
        check(
            &base.replace("w:numId='7'", "w:numId='8'"),
            "missing numbering instance",
        );
    }

    #[test]
    fn rejects_conflicting_direct_paragraph_properties() {
        let catalog = catalog(LEVEL, INSTANCE);
        for (props, expected) in [
            ("<w:jc w:val='center'/>", "alignment conflicts"),
            ("<w:ind w:left='480'/>", "indents conflict"),
            ("<w:ind w:left='600' w:hanging='270'/>", "indents conflict"),
            ("<w:ind w:firstLine='0'/>", "indents conflict"),
            (
                "<w:tabs><w:tab w:val='num' w:pos='600'/></w:tabs>",
                "unsupported paragraph property w:tabs",
            ),
        ] {
            let body = paragraph_with(&format!("{NUM_PR}{props}"));
            let error = direct_list_specs(&document(&body, Some(&catalog)))
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected), "{props}: {error}");
        }
    }
}
