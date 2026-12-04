//! Additional settings guards for the sectioned profiles.

use super::{Check, Children, IGNORABLE, Profile, attrs, content};
use crate::{
    Diagnostic, Result, Rule,
    editor::{ALTERNATE, ImportedDocument, resource_fields::Part},
    xml::{Content, Node},
};

pub(super) fn verify_settings(
    doc: &ImportedDocument,
    profile: Profile,
    has_tables: bool,
    has_inline_page_breaks: bool,
    has_decimal_tabs: bool,
) -> Result<bool> {
    let Some((path, root)) = Part::Settings.load(&doc.package, &doc.main)? else {
        if has_decimal_tabs {
            return Err(Diagnostic::new(Rule::UnsupportedProfile, DECIMAL_SYMBOL).into());
        }
        return Ok(false);
    };
    let checked = (|| {
        if has_inline_page_breaks {
            inline_page_break_settings(&root)?;
        }
        if has_decimal_tabs {
            decimal_tab_settings(&root)?;
        }
        page_settings(&root, profile, has_tables)
    })();
    checked.map_err(|message| {
        Diagnostic::new(Rule::UnsupportedProfile, message)
            .at(path)
            .into()
    })
}

pub(super) fn default_tab_interval(doc: &ImportedDocument, body: &Node) -> Result<Option<i32>> {
    let has_unset_tabs = body.elements().any(|p| {
        p.name == "w:p"
            && p.child("w:pPr")
                .and_then(|props| props.child("w:tabs"))
                .is_none()
            && p.elements()
                .any(|run| run.name == "w:r" && run.child("w:tab").is_some())
    });
    if !has_unset_tabs {
        return Ok(None);
    }
    declared_default_tab_interval(doc)
}

pub(super) fn declared_default_tab_interval(doc: &ImportedDocument) -> Result<Option<i32>> {
    let Some((part, root)) = Part::Settings.load(&doc.package, &doc.main)? else {
        return Ok(None);
    };
    let check = || -> std::result::Result<Option<i32>, String> {
        let mut stops = root
            .elements()
            .filter(|node| node.name == "w:defaultTabStop");
        let Some(stop) = stops.next() else {
            return Ok(None);
        };
        if stops.next().is_some() {
            return Err("duplicate w:defaultTabStop".into());
        }
        attrs(stop, &["w:val"])?;
        content(stop, Children::Empty)?;
        let twips = stop
            .get("w:val")
            .and_then(|value| value.parse::<i32>().ok())
            .filter(|&value| value > 0)
            .ok_or("w:defaultTabStop requires positive integer twips")?;
        Ok(Some(twips))
    };
    check().map_err(|message| {
        Diagnostic::new(Rule::UnsupportedProfile, message)
            .at(part)
            .into()
    })
}

const DECIMAL_SYMBOL: &str = r#"decimal tabs require explicit w:decimalSymbol w:val=".""#;

pub(super) fn has_decimal_tab(paragraph: &Node) -> bool {
    paragraph.name == "w:p"
        && paragraph
            .child("w:pPr")
            .and_then(|props| props.child("w:tabs"))
            .is_some_and(|stops| {
                stops
                    .elements()
                    .any(|tab| tab.name == "w:tab" && tab.get("w:val") == Some("decimal"))
            })
}

pub(super) fn decimal_tab_runs<'a>(runs: impl Iterator<Item = &'a Node>) -> Check {
    let unsupported = "decimal tabs require ordinary text runs and hard line breaks";
    for run in runs {
        if run.name != "w:r" {
            return Err(unsupported.into());
        }
        for item in run.elements() {
            match item.name.as_str() {
                "w:rPr" | "w:tab" | "w:cr" => (),
                "w:br" if matches!(item.get("w:type"), None | Some("textWrapping")) => (),
                "w:t" => {
                    if item.children.iter().any(
                        |child| matches!(child, Content::Text(text) if text.chars().any(char::is_control)),
                    ) {
                        return Err("decimal tab text requires explicit tab and break elements".into());
                    }
                }
                _ => return Err(unsupported.into()),
            }
        }
    }
    Ok(())
}

fn decimal_tab_settings(root: &Node) -> Check {
    let mut symbols = root
        .elements()
        .filter(|node| node.name == "w:decimalSymbol");
    let symbol = symbols.next().ok_or(DECIMAL_SYMBOL)?;
    if symbols.next().is_some() {
        return Err("duplicate w:decimalSymbol in w:settings with decimal tabs".into());
    }
    attrs(symbol, &["w:val"])?;
    content(symbol, Children::Empty)?;
    if symbol.get("w:val") != Some(".") {
        return Err(DECIMAL_SYMBOL.into());
    }
    Ok(())
}

fn inline_page_break_settings(root: &Node) -> Check {
    let mut compatibility = root.elements().filter(|node| node.name == "w:compat");
    let Some(compat) = compatibility.next() else {
        return Ok(());
    };
    if compatibility.next().is_some() {
        return Err("duplicate w:compat in w:settings with inline page breaks".into());
    }
    content(compat, Children::Elements)?;
    let mut modes = compat
        .elements()
        .filter(|node| node.name == "w:splitPgBreakAndParaMark");
    if let Some(mode) = modes.next() {
        if modes.next().is_some() {
            return Err("duplicate w:splitPgBreakAndParaMark in w:compat".into());
        }
        inactive_switch(mode, "inline page break compatibility setting")?;
    }
    Ok(())
}

fn page_settings(
    root: &Node,
    profile: Profile,
    has_tables: bool,
) -> std::result::Result<bool, String> {
    attrs(root, &[IGNORABLE])?;
    content(root, Children::Elements)?;
    if root.child(ALTERNATE).is_some() {
        return Err("unsupported alternate settings content".into());
    }
    if has_tables {
        if root.child("w:defaultTableStyle").is_some() {
            return Err("unsupported w:defaultTableStyle setting".into());
        }
        for switch in root.elements().filter(|node| node.name == "w:linkStyles") {
            inactive_switch(switch, "setting")?;
        }
    }
    // Only these direct switches are inspected. The sheet-count companion
    // to book-fold printing does not enable that layout mode on its own.
    let mut even_page_stories = false;
    for name in [
        "w:mirrorMargins",
        "w:gutterAtTop",
        "w:bookFoldPrinting",
        "w:bookFoldRevPrinting",
        "w:printTwoOnOne",
        "w:evenAndOddHeaders",
    ] {
        let mut switches = root.elements().filter(|node| node.name == name);
        let Some(switch) = switches.next() else {
            continue;
        };
        if switches.next().is_some() {
            return Err(format!("duplicate {name} in w:settings"));
        }
        if name == "w:evenAndOddHeaders" && profile.allows_story_variants() {
            even_page_stories = on_off_switch(switch, "setting")?;
        } else {
            inactive_switch(switch, "setting")?;
        }
    }
    Ok(even_page_stories)
}

pub(super) fn inactive_switch(switch: &Node, location: &str) -> Check {
    if on_off_switch(switch, location)? {
        Err(format!("unsupported active {location} {}", switch.name))
    } else {
        Ok(())
    }
}

pub(super) fn on_off_switch(switch: &Node, location: &str) -> std::result::Result<bool, String> {
    attrs(switch, &["w:val"])?;
    content(switch, Children::Empty)?;
    let name = &switch.name;
    match switch.get("w:val") {
        Some("0" | "false" | "off") => Ok(false),
        None | Some("1" | "true" | "on") => Ok(true),
        _ => Err(format!("unreadable {location} {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        resolve_font_sizes, resolve_sectioned_direct_font_faces,
        resolve_sectioned_direct_font_flow, resolve_sectioned_font_sizes,
        resolve_sectioned_table_flow, resolve_story_font_sizes, verify_direct_flow,
        verify_document_profile, verify_plain_flow,
    };
    use super::*;

    #[test]
    fn trailing_break_requires_inactive_paragraph_mark_splitting() {
        let check = |switch| {
            inline_page_break_settings(&parse(
                "settings",
                &format!("<w:compat>{switch}</w:compat>"),
            ))
        };
        assert!(check(r#"<w:splitPgBreakAndParaMark w:val="false"/>"#).is_ok());
        assert!(
            check("<w:splitPgBreakAndParaMark/>")
                .unwrap_err()
                .contains("unsupported active")
        );
        assert!(check(r#"<w:splitPgBreakAndParaMark w:val="maybe"/>"#).is_err());
        assert!(
            check(
                r#"<w:splitPgBreakAndParaMark w:val="0"/><w:splitPgBreakAndParaMark w:val="0"/>"#
            )
            .is_err()
        );
    }

    #[test]
    fn named_faces_use_the_compatibility_guard_only_when_a_trailing_break_is_present() {
        let before = "<w:p><w:r><w:t>A</w:t></w:r>";
        let after = "</w:p><w:p><w:r><w:t>B</w:t></w:r></w:p><w:sectPr/>";
        for (switch, accepted) in [
            ("", true),
            ("<w:splitPgBreakAndParaMark w:val='0'/>", true),
            ("<w:splitPgBreakAndParaMark/>", false),
            ("<w:splitPgBreakAndParaMark w:val='maybe'/>", false),
        ] {
            let settings = format!("<w:compat>{switch}</w:compat>");
            let flat = document(&format!("{before}{after}"), &settings);
            assert!(resolve_sectioned_direct_font_faces(&flat, 768, "Primary").is_ok());
            let split = document(
                &format!("{before}<w:r><w:br w:type='page'/></w:r>{after}"),
                &settings,
            );
            let result = resolve_sectioned_direct_font_faces(&split, 768, "Primary");
            if accepted {
                assert_eq!(result.unwrap()[0].trailing_page_break, Some(1));
            } else {
                let error = result.unwrap_err();
                assert!(
                    error.to_string().contains("w:splitPgBreakAndParaMark"),
                    "{error}"
                );
            }
        }
    }
    use crate::{
        editor::SectionStoryKind,
        opc::{Package, PackagePlan, RelationshipType, Target},
        xml::{R, W},
    };

    fn parse(name: &str, children: &str) -> Node {
        Node::parse(
            format!("<w:{name} xmlns:w='{W}' xmlns:r='{R}'>{children}</w:{name}>").as_bytes(),
        )
        .unwrap()
    }

    fn document(body: &str, settings: &str) -> ImportedDocument {
        let mut package = ImportedDocument::open(include_bytes!("../../../assets/default.docx"))
            .unwrap()
            .package;
        package.put("word/document.xml", main(body)).unwrap();
        package
            .put(
                "word/styles.xml",
                parse(
                    "styles",
                    "<w:style w:styleId='Base'><w:rPr><w:sz w:val='21'/></w:rPr></w:style>\
                     <w:style w:styleId='Normal' w:default='1'><w:basedOn w:val='Base'/></w:style>\
                     <w:style w:styleId='Banner'><w:rPr><w:sz w:val='25'/></w:rPr></w:style>",
                ),
            )
            .unwrap();

        // Move the selected settings part, leaving the conventional path as
        // an orphan with an active option that must not affect eligibility.
        let path = "word/layout-settings.xml";
        let rel_path = "word/_rels/document.xml.rels";
        let mut rels = package.xml(rel_path).unwrap();
        rels.elements_mut()
            .find(|child| child.get("Target") == Some("settings.xml"))
            .unwrap()
            .set("Target", "layout-settings.xml");
        package.put(rel_path, rels).unwrap();
        package
            .content_type(
                path,
                "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml",
            )
            .unwrap();
        package.put(path, parse("settings", settings)).unwrap();
        package
            .put(
                "word/settings.xml",
                parse("settings", "<w:mirrorMargins/><w:evenAndOddHeaders/>"),
            )
            .unwrap();
        reopen(package)
    }

    fn reopen(package: Package) -> ImportedDocument {
        let bytes = PackagePlan::new(package).unwrap().to_bytes().unwrap();
        ImportedDocument::open(&bytes).unwrap()
    }

    fn main(body: &str) -> Node {
        parse("document", &format!("<w:body>{body}</w:body>"))
    }

    #[test]
    fn default_tabs_read_only_the_positive_pitch_from_the_related_settings() {
        let body = "<w:p><w:r><w:t>A</w:t><w:tab/><w:t>B</w:t></w:r></w:p>";
        let read = |settings| {
            default_tab_interval(
                &document(body, settings),
                main(body).child("w:body").unwrap(),
            )
        };
        assert_eq!(read("<w:defaultTabStop w:val='301'/>").unwrap(), Some(301));
        assert_eq!(read("").unwrap(), None);
        for invalid in [
            "<w:defaultTabStop w:val='0'/>",
            "<w:defaultTabStop w:val='-300'/>",
            "<w:defaultTabStop w:val='3.2'/>",
            "<w:defaultTabStop w:val='300'/><w:defaultTabStop w:val='480'/>",
        ] {
            let error = read(invalid).unwrap_err().to_string();
            assert!(
                error.contains("word/layout-settings.xml") && error.contains("w:defaultTabStop"),
                "{error}"
            );
        }
    }

    #[test]
    fn decimal_tabs_require_a_single_period_setting_in_the_selected_part() {
        let body = "<w:p><w:pPr><w:tabs><w:tab w:val='decimal' w:pos='800'/></w:tabs></w:pPr>\
                    <w:r><w:tab/><w:t>1.2</w:t></w:r></w:p>";
        let period = "<w:decimalSymbol w:val='.'/>";
        assert!(resolve_sectioned_table_flow(&document(body, period), 768).is_ok());
        for (settings, message) in [
            ("", DECIMAL_SYMBOL),
            ("<w:decimalSymbol w:val=','/>", DECIMAL_SYMBOL),
            ("<w:decimalSymbol/>", DECIMAL_SYMBOL),
            (
                "<w:decimalSymbol w:val='.'/><w:decimalSymbol w:val='.'/>",
                "duplicate w:decimalSymbol",
            ),
        ] {
            let error = resolve_sectioned_table_flow(&document(body, settings), 768)
                .unwrap_err()
                .to_string();
            assert!(error.contains("word/layout-settings.xml"), "{error}");
            assert!(error.contains(message), "{error}");
        }
        for (old, new, message) in [
            (
                "</w:tabs>",
                "<w:tab w:val='left' w:pos='900'/></w:tabs>",
                "a decimal tab stop must be the only direct stop",
            ),
            (
                "<w:tab/><w:t>1.2</w:t>",
                "<w:tab/><w:t>1.2</w:t><w:br w:type='page'/>",
                "decimal tabs require ordinary text runs and hard line breaks",
            ),
            (
                "</w:p>",
                "<w:bookmarkStart w:id='0' w:name='B'/></w:p>",
                "decimal tabs require ordinary text runs and hard line breaks",
            ),
            (
                "<w:tab/><w:t>1.2</w:t>",
                "<w:t>&#9;1.2</w:t>",
                "decimal tab text requires explicit tab and break elements",
            ),
        ] {
            let error =
                resolve_sectioned_table_flow(&document(&body.replace(old, new), period), 768)
                    .unwrap_err()
                    .to_string();
            assert!(error.contains(message), "{error}");
        }
    }

    #[test]
    fn sectioned_body_rgb_does_not_enable_default_or_inherited_colors() {
        let doc = document(
            "<w:p><w:r><w:rPr><w:color w:val='112233'/></w:rPr><w:t>A</w:t></w:r></w:p>",
            "",
        );
        assert!(resolve_sectioned_table_flow(&doc, 640).is_ok());
        for styles in [
            "<w:docDefaults><w:rPrDefault><w:rPr><w:color w:val='112233'/></w:rPr>\
             </w:rPrDefault></w:docDefaults>",
            "<w:style w:type='paragraph' w:styleId='Normal' w:default='1'>\
             <w:rPr><w:color w:val='112233'/></w:rPr></w:style>",
        ] {
            let mut package = doc.package.clone();
            package
                .put("word/styles.xml", parse("styles", styles))
                .unwrap();
            let error = resolve_sectioned_table_flow(&reopen(package), 640).unwrap_err();
            assert!(
                error.to_string().contains("inherited run property w:color"),
                "{error}"
            );
        }
    }

    #[test]
    fn resolves_boundary_paragraphs_without_widening_legacy_profiles() {
        let doc = document(
            "<w:p><w:pPr><w:pStyle w:val='Base'/><w:sectPr/><!-- last element --></w:pPr>\
                <w:r><w:rPr><w:sz w:val='30'/></w:rPr><w:t>A</w:t></w:r></w:p>\
             <w:p><w:pPr><w:sectPr/></w:pPr></w:p>\
             <w:p><w:r><w:t>B</w:t></w:r></w:p><w:sectPr/>",
            "<w:mirrorMargins w:val='off'/><w:gutterAtTop w:val='false'/>\
             <w:bookFoldPrinting w:val='0'/><w:bookFoldRevPrinting w:val='false'/>\
             <w:printTwoOnOne w:val='0'/><w:zoom w:percent='100'/>",
        );
        let resolved = resolve_sectioned_font_sizes(&doc, 640).unwrap();
        assert_eq!(
            resolved
                .iter()
                .map(|p| (p.default_size, p.run_sizes.as_slice()))
                .collect::<Vec<_>>(),
            [(672, [960].as_slice()), (672, &[]), (672, &[672])]
        );

        let boundary = document("<w:p><w:pPr><w:sectPr/></w:pPr></w:p><w:p/>", "");
        for error in [
            verify_plain_flow(&boundary).err().unwrap(),
            verify_direct_flow(&boundary).err().unwrap(),
            resolve_font_sizes(&boundary, 640).err().unwrap(),
        ] {
            assert!(
                error
                    .to_string()
                    .contains("unsupported paragraph property w:sectPr")
            );
        }
    }

    #[test]
    fn table_style_overrides_are_rejected_only_for_table_import() {
        for (markup, message) in [
            (
                "<w:defaultTableStyle w:val='TableNormal'/>",
                "unsupported w:defaultTableStyle setting",
            ),
            ("<w:linkStyles/>", "unsupported active setting w:linkStyles"),
        ] {
            let settings = parse("settings", markup);
            assert!(page_settings(&settings, Profile::SectionedTableFlow, false).is_ok());
            assert_eq!(
                page_settings(&settings, Profile::SectionedTableFlow, true).unwrap_err(),
                message
            );
        }
    }

    #[test]
    fn rejects_hidden_misordered_or_duplicate_section_properties() {
        for (body, expected) in [
            (
                "<w:p><w:pPr><w:sectPr/><w:keepLines/></w:pPr></w:p>",
                "w:sectPr must be the last property in w:pPr",
            ),
            (
                "<w:p><w:pPr><w:sectPr/><w:sectPr/></w:pPr></w:p>",
                "duplicate w:sectPr in w:pPr",
            ),
            (
                "<w:p><w:r/><w:pPr><w:sectPr/></w:pPr></w:p>",
                "duplicate or misplaced w:pPr",
            ),
            (
                "<w:p><w:pPr/><w:pPr><w:sectPr/></w:pPr></w:p>",
                "duplicate or misplaced w:pPr",
            ),
            ("<w:p><w:sectPr/></w:p>", "unsupported w:sectPr"),
            (
                "<w:p><w:pPr><w:rPr><w:sectPr/></w:rPr></w:pPr></w:p>",
                "unsupported content in w:rPr",
            ),
            (
                "<w:p/><w:sectPr/><w:p/>",
                "section properties must be unique and terminal",
            ),
            (
                "<w:p/><w:sectPr/><w:sectPr/>",
                "section properties must be unique and terminal",
            ),
        ] {
            let error = verify_document_profile(&main(body), Profile::SectionedFontSizes)
                .err()
                .unwrap();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
            assert!(error.to_string().contains(expected), "{body}: {error}");
        }
    }

    #[test]
    fn checks_the_same_section_leaves_at_both_locations() {
        for (property, expected) in [
            ("<w:cols><w:col/></w:cols>", "unsupported content in w:cols"),
            ("<w:pgMar w:gutter='bad'/>", "unreadable w:pgMar attribute"),
            ("<w:pgSz/><w:pgSz/>", "duplicate w:pgSz in w:sectPr"),
            (
                "<w:sectPrChange/>",
                "unsupported section property w:sectPrChange",
            ),
        ] {
            for body in [
                format!("<w:p/><w:sectPr>{property}</w:sectPr>"),
                format!("<w:p><w:pPr><w:sectPr>{property}</w:sectPr></w:pPr></w:p><w:p/>"),
            ] {
                let error = verify_document_profile(&main(&body), Profile::SectionedFontSizes)
                    .err()
                    .unwrap();
                assert!(error.to_string().contains(expected), "{body}: {error}");
            }
        }
    }

    #[test]
    fn rejects_active_geometry_switches_in_selected_settings_only() {
        let doc = document("<w:p/><w:sectPr/>", "<w:bookFoldPrinting/>");
        let error = resolve_sectioned_font_sizes(&doc, 640).err().unwrap();
        assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
        assert_eq!(error.path(), Some("word/layout-settings.xml"));
        assert!(
            error
                .to_string()
                .contains("unsupported active setting w:bookFoldPrinting")
        );
        assert!(resolve_font_sizes(&doc, 640).is_ok());

        for (markup, expected) in [
            ("<w:mirrorMargins/>", "active setting w:mirrorMargins"),
            ("<w:gutterAtTop w:val='1'/>", "active setting w:gutterAtTop"),
            (
                "<w:bookFoldRevPrinting w:val='on'/>",
                "active setting w:bookFoldRevPrinting",
            ),
            (
                "<w:printTwoOnOne w:val='true'/>",
                "active setting w:printTwoOnOne",
            ),
            (
                "<w:gutterAtTop w:val='no'/>",
                "unreadable setting w:gutterAtTop",
            ),
            (
                "<w:mirrorMargins w:val='0'/><w:mirrorMargins w:val='0'/>",
                "duplicate w:mirrorMargins",
            ),
            (
                "<w:gutterAtTop w:val='0'><w:x/></w:gutterAtTop>",
                "unsupported content in w:gutterAtTop",
            ),
            (
                "<mc:AlternateContent xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'/>",
                "unsupported alternate settings content",
            ),
        ] {
            for profile in [Profile::SectionedFontSizes, Profile::SectionedTableFlow] {
                let error = page_settings(&parse("settings", markup), profile, false).unwrap_err();
                assert!(error.contains(expected), "{markup}: {error}");
            }
        }
    }

    fn add_story(package: &mut Package, kind: &str, mime_kind: &str, root: Node) -> String {
        let target = format!("stories/relocated-{kind}.xml");
        let path = format!("word/{target}");
        package.put(&path, root).unwrap();
        package
            .content_type(
                &path,
                &format!(
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.{mime_kind}+xml"
                ),
            )
            .unwrap();
        package
            .relation("word/document.xml", kind, &target)
            .unwrap()
    }

    #[test]
    fn resolves_only_direct_default_slots_and_relocated_story_sizes() {
        let mut package = document("", "<w:evenAndOddHeaders w:val='false'/>").package;
        let header = add_story(
            &mut package,
            "header",
            "header",
            parse(
                "hdr",
                "<w:p><w:pPr><w:pStyle w:val='Banner'/><w:jc w:val='left'/></w:pPr>\
                 <w:r><w:t>A</w:t><w:br w:clear='none'/><w:t>B</w:t></w:r>\
                 <w:r><w:rPr><w:sz w:val='30'/></w:rPr><w:cr/><w:br w:type='textWrapping'/></w:r>\
                 <w:r/></w:p><w:p/>",
            ),
        );
        let footer = add_story(&mut package, "footer", "footer", parse("ftr", "<w:p/>"));
        package
            .put(
                "word/document.xml",
                main(&format!(
                    "<w:p><w:pPr><w:sectPr><w:headerReference w:type='default' r:id='{header}'/>\
                     <w:titlePg w:val='0'/></w:sectPr></w:pPr></w:p><w:p/>\
                     <w:sectPr><w:footerReference w:type='default' r:id='{footer}'/></w:sectPr>"
                )),
            )
            .unwrap();
        let doc = reopen(package);
        assert_eq!(resolve_sectioned_font_sizes(&doc, 640).unwrap().len(), 2);
        let mut stories = doc.stories().unwrap();
        assert_eq!(stories.len(), 3);
        assert!(stories[1].inherited);
        assert_eq!(stories[0].part_name, stories[1].part_name);
        for story in &stories[..2] {
            let sizes = resolve_story_font_sizes(&doc, story, 640).unwrap();
            assert_eq!(sizes.len(), story.blocks.len());
            assert_eq!(sizes[0].default_size, 800);
            assert_eq!(sizes[0].run_sizes, [800, 960, 800]);
            assert_eq!(
                sizes[0].run_sizes.len(),
                story.inline_structure(0).unwrap().len()
            );
            assert_eq!(sizes[1].default_size, 672);
            assert!(sizes[1].run_sizes.is_empty());
        }
        assert_eq!(stories[2].kind, SectionStoryKind::Footer);
        assert_eq!(
            resolve_story_font_sizes(&doc, &stories[2], 640)
                .unwrap()
                .len(),
            1
        );
        let footer = stories.pop().unwrap();
        stories[0].part_name = footer.part_name;
        let error = resolve_story_font_sizes(&doc, &stories[0], 640)
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .contains("incorrect header part content type")
        );
    }

    #[test]
    fn sectioned_table_flow_accepts_all_story_slots_and_resolves_their_content() {
        use crate::HeaderFooterType::{Default, Even, First};

        let mut package = document("", "<w:evenAndOddHeaders/>").package;
        let header = add_story(
            &mut package,
            "header",
            "header",
            parse("hdr", "<w:p><w:r><w:t>Header</w:t></w:r></w:p>"),
        );
        let footer = add_story(
            &mut package,
            "footer",
            "footer",
            parse("ftr", "<w:p><w:r><w:t>Footer</w:t></w:r></w:p>"),
        );
        let references = ["default", "first", "even"]
            .map(|variant| {
                format!(
                    "<w:headerReference w:type='{variant}' r:id='{header}'/>\
                     <w:footerReference w:type='{variant}' r:id='{footer}'/>"
                )
            })
            .concat();
        package
            .put(
                "word/document.xml",
                main(&format!(
                    "<w:p><w:pPr><w:sectPr>{references}<w:titlePg/></w:sectPr></w:pPr></w:p>\
                     <w:p/><w:sectPr>{references}<w:titlePg w:val='on'/></w:sectPr>"
                )),
            )
            .unwrap();
        let doc = reopen(package);
        let flow = resolve_sectioned_table_flow(&doc, 640).unwrap();
        assert!(flow.even_page_stories);
        assert_eq!(flow.paragraphs.len(), 2);
        let (named, even_pages) = resolve_sectioned_direct_font_flow(&doc, 640, "Primary").unwrap();
        assert_eq!(named.len(), 2);
        assert!(even_pages);
        assert!(resolve_sectioned_font_sizes(&doc, 640).is_err());
        let sections = doc.sections().unwrap();
        assert_eq!(sections.len(), 2);
        for section in sections {
            assert_eq!(
                section.layout.get(&crate::editor::LayoutField::TitlePage),
                Some(&crate::editor::LayoutValue::Boolean(true))
            );
        }

        let stories = doc.stories().unwrap();
        assert_eq!(stories.len(), 12);
        for (section_index, slots) in stories.as_chunks::<6>().0.iter().enumerate() {
            use SectionStoryKind::{Footer, Header};
            assert_eq!(
                slots
                    .iter()
                    .map(|s| (s.kind, s.variant))
                    .collect::<Vec<_>>(),
                [
                    (Header, Default),
                    (Header, First),
                    (Header, Even),
                    (Footer, Default),
                    (Footer, First),
                    (Footer, Even),
                ]
            );
            for story in slots {
                assert_eq!(story.section_index, section_index);
                assert_eq!(
                    resolve_story_font_sizes(&doc, story, 640).unwrap()[0].run_sizes,
                    [672]
                );
            }
        }
    }

    #[test]
    fn layered_and_named_flows_keep_strict_section_story_slots() {
        for (property, expected) in [
            (
                "<w:headerReference w:type='first' r:id='a'/>\
                 <w:headerReference w:type='first' r:id='b'/>",
                "duplicate w:headerReference of type \"first\"",
            ),
            (
                "<w:footerReference w:type='even' r:id='a'/>\
                 <w:footerReference w:type='even' r:id='a'/>",
                "duplicate w:footerReference of type \"even\"",
            ),
            (
                "<w:headerReference w:type='odd' r:id='a'/>",
                "requires w:type default, first, or even",
            ),
            (
                "<w:footerReference r:id='a'/>",
                "requires w:type default, first, or even",
            ),
            (
                "<w:footerReference w:type='even' r:id=''/>",
                "requires a nonempty r:id",
            ),
            (
                "<w:headerReference w:type='first' r:id='a'><w:p/></w:headerReference>",
                "unsupported content in w:headerReference",
            ),
            (
                "<w:headerReference w:type='even' r:id='absent'/>",
                "expected a header relationship",
            ),
            ("<w:titlePg/><w:titlePg/>", "duplicate w:titlePg"),
            (
                "<w:titlePg><w:p/></w:titlePg>",
                "unsupported content in w:titlePg",
            ),
            (
                "<w:pgNumType w:start='2'/>",
                "unsupported section property w:pgNumType",
            ),
        ] {
            for body in [
                format!("<w:p/><w:sectPr>{property}</w:sectPr>"),
                format!("<w:p><w:pPr><w:sectPr>{property}</w:sectPr></w:pPr></w:p><w:p/>"),
            ] {
                let doc = document(&body, "");
                for error in [
                    resolve_sectioned_table_flow(&doc, 640).unwrap_err(),
                    resolve_sectioned_direct_font_flow(&doc, 640, "Primary").unwrap_err(),
                ] {
                    assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
                    assert!(error.to_string().contains(expected), "{body}: {error}");
                }
            }
        }
    }

    #[test]
    fn rejects_unsupported_or_malformed_section_story_references() {
        for (reference, expected) in [
            (
                "<w:headerReference w:type='first' r:id='rId1'/>",
                "only default",
            ),
            (
                "<w:footerReference w:type='even' r:id='rId1'/>",
                "only default",
            ),
            ("<w:footerReference r:id='rId1'/>", "only default"),
            (
                "<w:headerReference w:type='default'/>",
                "requires a nonempty r:id",
            ),
            (
                "<w:headerReference w:type='default' w:id='x'/>",
                "unsupported w:headerReference attribute",
            ),
            (
                "<w:headerReference w:type='default' r:id='rId1'><w:p/></w:headerReference>",
                "unsupported content",
            ),
            (
                "<w:headerReference w:type='default' r:id='rId1'/><w:headerReference w:type='default' r:id='rId2'/>",
                "duplicate w:headerReference",
            ),
            (
                "<w:footerReference w:type='default' r:id='absent'/>",
                "expected a footer relationship",
            ),
        ] {
            for body in [
                format!("<w:p/><w:sectPr>{reference}</w:sectPr>"),
                format!("<w:p><w:pPr><w:sectPr>{reference}</w:sectPr></w:pPr></w:p><w:p/>"),
            ] {
                let doc = document(&body, "");
                let error = resolve_sectioned_font_sizes(&doc, 640).err().unwrap();
                assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
                assert!(error.to_string().contains(expected), "{body}: {error}");
            }
        }
        let legacy = document(
            "<w:p/><w:sectPr><w:headerReference w:type='default' r:id='rId1'/></w:sectPr>",
            "",
        );
        for error in [
            verify_plain_flow(&legacy).err().unwrap(),
            verify_direct_flow(&legacy).err().unwrap(),
            resolve_font_sizes(&legacy, 640).err().unwrap(),
        ] {
            assert!(
                error
                    .to_string()
                    .contains("unsupported section property w:headerReference")
            );
        }
    }

    #[test]
    fn checks_relationship_kind_mode_and_physical_story_type() {
        for (relation_kind, mime_kind, root, expected) in [
            ("footer", "footer", "ftr", "expected a header relationship"),
            (
                "header",
                "footer",
                "hdr",
                "incorrect header part content type",
            ),
            ("header", "header", "ftr", "expected w:hdr"),
        ] {
            let mut package = document("", "").package;
            let id = add_story(
                &mut package,
                relation_kind,
                mime_kind,
                parse(root, "<w:p/>"),
            );
            for variant in ["default", "first", "even"] {
                package.put("word/document.xml", main(&format!(
                    "<w:p/><w:sectPr><w:headerReference w:type='{variant}' r:id='{id}'/></w:sectPr>"
                ))).unwrap();
                let doc = reopen(package.clone());
                let error = if variant == "default" {
                    resolve_sectioned_font_sizes(&doc, 640).unwrap_err()
                } else {
                    resolve_sectioned_table_flow(&doc, 640).unwrap_err()
                };
                assert!(error.to_string().contains(expected), "{error}");
            }
        }
        let mut package = document("", "").package;
        let id = package
            .add_relationship(
                "word/document.xml",
                &RelationshipType::new(&format!("{R}/header")).unwrap(),
                Target::External("https://example.invalid/header.xml".into()),
            )
            .unwrap();
        for variant in ["default", "even"] {
            package.put("word/document.xml", main(&format!(
                "<w:p/><w:sectPr><w:headerReference w:type='{variant}' r:id='{id}'/></w:sectPr>"
            ))).unwrap();
            let doc = reopen(package.clone());
            let error = if variant == "default" {
                resolve_sectioned_font_sizes(&doc, 640).unwrap_err()
            } else {
                resolve_sectioned_table_flow(&doc, 640).unwrap_err()
            };
            assert!(error.to_string().contains("external relationship"));
        }
    }

    #[test]
    fn rejects_active_and_malformed_title_and_even_page_switches() {
        for (attributes, expected) in [
            ("", "active"),
            (" w:val='1'", "active"),
            (" w:val='true'", "active"),
            (" w:val='on'", "active"),
            (" w:val='junk'", "unreadable"),
        ] {
            let doc = document(
                &format!("<w:p/><w:sectPr><w:titlePg{attributes}/></w:sectPr>"),
                "",
            );
            let error = resolve_sectioned_font_sizes(&doc, 640).err().unwrap();
            assert!(
                error
                    .to_string()
                    .contains(&format!("{expected} section property w:titlePg"))
            );
            if expected == "active" {
                assert!(resolve_font_sizes(&doc, 640).is_ok());
                assert!(
                    !resolve_sectioned_table_flow(&doc, 640)
                        .unwrap()
                        .even_page_stories
                );
            } else {
                let error = resolve_sectioned_table_flow(&doc, 640).unwrap_err();
                assert!(
                    error
                        .to_string()
                        .contains("unreadable section property w:titlePg")
                );
            }
            let doc = document(
                "<w:p/><w:sectPr/>",
                &format!("<w:evenAndOddHeaders{attributes}/>"),
            );
            let error = resolve_sectioned_font_sizes(&doc, 640).err().unwrap();
            assert_eq!(error.path(), Some("word/layout-settings.xml"));
            assert!(
                error
                    .to_string()
                    .contains(&format!("{expected} setting w:evenAndOddHeaders"))
            );
            assert!(resolve_font_sizes(&doc, 640).is_ok());
            if expected == "active" {
                assert!(
                    resolve_sectioned_table_flow(&doc, 640)
                        .unwrap()
                        .even_page_stories
                );
            } else {
                let error = resolve_sectioned_table_flow(&doc, 640).unwrap_err();
                assert_eq!(error.path(), Some("word/layout-settings.xml"));
                assert!(
                    error
                        .to_string()
                        .contains("unreadable setting w:evenAndOddHeaders")
                );
            }
        }
        for value in ["0", "false", "off"] {
            let doc = document(
                &format!("<w:p/><w:sectPr><w:titlePg w:val='{value}'/></w:sectPr>"),
                &format!("<w:evenAndOddHeaders w:val='{value}'/>"),
            );
            assert!(resolve_sectioned_font_sizes(&doc, 640).is_ok());
            // The conventional orphan enables even pages, but is not selected.
            assert!(
                !resolve_sectioned_table_flow(&doc, 640)
                    .unwrap()
                    .even_page_stories
            );
        }
        let boundary = document(
            "<w:p><w:pPr><w:sectPr><w:titlePg/></w:sectPr></w:pPr></w:p><w:p/>",
            "",
        );
        let error = resolve_sectioned_font_sizes(&boundary, 640).err().unwrap();
        assert!(
            error
                .to_string()
                .contains("active section property w:titlePg")
        );
    }

    #[test]
    fn sectioned_table_flow_rejects_duplicate_or_opaque_even_page_settings() {
        for (setting, expected) in [
            (
                "<w:evenAndOddHeaders/><w:evenAndOddHeaders w:val='off'/>",
                "duplicate w:evenAndOddHeaders",
            ),
            (
                "<w:evenAndOddHeaders w:val='off'><w:p/></w:evenAndOddHeaders>",
                "unsupported content in w:evenAndOddHeaders",
            ),
            (
                "<w:evenAndOddHeaders w:unknown='off'/>",
                "unsupported w:evenAndOddHeaders attribute",
            ),
        ] {
            let doc = document("<w:p/>", setting);
            let error = resolve_sectioned_table_flow(&doc, 640).unwrap_err();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
            assert_eq!(error.path(), Some("word/layout-settings.xml"));
            assert!(error.to_string().contains(expected), "{setting}: {error}");
        }
    }

    #[test]
    fn sectioned_table_flow_does_not_enable_even_pages_without_a_settings_relationship() {
        let mut package = document("<w:p/>", "<w:evenAndOddHeaders/>").package;
        let path = "word/_rels/document.xml.rels";
        let mut rels = package.xml(path).unwrap();
        rels.children.retain(|child| {
            !matches!(child, crate::xml::Content::Element(element)
                if element.get("Target") == Some("layout-settings.xml"))
        });
        package.put(path, rels).unwrap();
        let flow = resolve_sectioned_table_flow(&reopen(package), 640).unwrap();
        assert!(!flow.even_page_stories);
    }

    #[test]
    fn rejects_opaque_story_markup_even_if_typed_views_drop_it() {
        for (markup, expected) in [
            ("<w:tbl/>", "unsupported w:tbl"),
            (
                "<w:p><w:pPr><w:spacing w:after='0'/></w:pPr></w:p>",
                "w:spacing",
            ),
            (
                "<w:p><w:pPr><w:keepLines w:val='0'/></w:pPr></w:p>",
                "w:keepLines",
            ),
            (
                "<w:p><w:pPr><w:jc w:val='both'/></w:pPr></w:p>",
                "expected explicit left, center, or right",
            ),
            (
                "<w:p><w:pPr><w:jc/></w:pPr></w:p>",
                "expected explicit left, center, or right",
            ),
            (
                "<w:p><w:pPr><w:jc w:val='center'/><w:jc w:val='right'/></w:pPr></w:p>",
                "duplicate",
            ),
            (
                "<w:p><w:pPr><w:jc w:val='right'><w:r/></w:jc></w:pPr></w:p>",
                "w:jc",
            ),
            (
                "<w:p><w:pPr><w:pStyle w:val='Missing'/></w:pPr></w:p>",
                "missing paragraph style",
            ),
            ("<w:p><w:r><w:drawing/></w:r></w:p>", "w:drawing"),
            (
                "<w:p><w:r><w:fldChar w:fldCharType='begin'/></w:r></w:p>",
                "w:fldChar",
            ),
            (
                "<w:p><w:hyperlink><w:r/></w:hyperlink></w:p>",
                "w:hyperlink",
            ),
            ("<w:p><w:r><w:tab/></w:r></w:p>", "w:tab"),
            (
                "<w:p><w:r><w:br w:type='page'/></w:r></w:p>",
                "ordinary story line breaks",
            ),
            (
                "<w:p><w:r><w:br w:type='column'/></w:r></w:p>",
                "ordinary story line breaks",
            ),
            (
                "<w:p><w:r><w:br w:type='bogus'/></w:r></w:p>",
                "ordinary story line breaks",
            ),
            ("<w:p><w:r><w:br w:clear='all'/></w:r></w:p>", "w:clear"),
            (
                "<w:p><w:r><w:t>A&#9;B</w:t></w:r></w:p>",
                "control character",
            ),
            ("<w:p><w:r><w:rPr><w:b/></w:rPr></w:r></w:p>", "w:b"),
            (
                "<w:p><w:r><w:rPr><w:sz w:val='bad'/></w:rPr></w:r></w:p>",
                "positive half-point",
            ),
        ] {
            let mut package = document("", "").package;
            let id = add_story(&mut package, "header", "header", parse("hdr", markup));
            for variant in ["default", "first", "even"] {
                package.put("word/document.xml", main(&format!(
                    "<w:p/><w:sectPr><w:headerReference w:type='{variant}' r:id='{id}'/></w:sectPr>"
                ))).unwrap();
                let doc = reopen(package.clone());
                assert!(resolve_sectioned_table_flow(&doc, 640).is_ok());
                assert_eq!(
                    resolve_sectioned_font_sizes(&doc, 640).is_ok(),
                    variant == "default"
                );
                let story = doc.stories().unwrap().pop().unwrap();
                let error = resolve_story_font_sizes(&doc, &story, 640).err().unwrap();
                assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
                assert!(error.to_string().contains(expected), "{markup}: {error}");
            }
        }
    }
}
