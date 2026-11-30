//! Additional settings guard for the sectioned font-size profile.

use super::{Check, Children, IGNORABLE, attrs, content};
use crate::{
    Diagnostic, Result, Rule,
    editor::{ALTERNATE, ImportedDocument, resource_fields::Part},
    xml::Node,
};

pub(super) fn verify_settings(doc: &ImportedDocument) -> Result<()> {
    if let Some((path, root)) = Part::Settings.load(&doc.package, &doc.main)? {
        page_settings(&root)
            .map_err(|message| Diagnostic::new(Rule::UnsupportedProfile, message).at(path))?;
    }
    Ok(())
}

fn page_settings(root: &Node) -> Check {
    attrs(root, &[IGNORABLE])?;
    content(root, Children::Elements)?;
    if root.child(ALTERNATE).is_some() {
        return Err("unsupported alternate settings content".into());
    }
    // Only these direct switches are inspected. The sheet-count companion
    // to book-fold printing does not enable that layout mode on its own.
    for name in [
        "w:mirrorMargins",
        "w:gutterAtTop",
        "w:bookFoldPrinting",
        "w:bookFoldRevPrinting",
        "w:printTwoOnOne",
    ] {
        let mut switches = root.elements().filter(|node| node.name == name);
        let Some(switch) = switches.next() else {
            continue;
        };
        if switches.next().is_some() {
            return Err(format!("duplicate {name} in w:settings"));
        }
        attrs(switch, &["w:val"])?;
        content(switch, Children::Empty)?;
        match switch.get("w:val") {
            Some("0" | "false" | "off") => (),
            None | Some("1" | "true" | "on") => {
                return Err(format!("unsupported active setting {name}"));
            }
            _ => return Err(format!("unreadable setting {name}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{
        Profile, resolve_font_sizes, resolve_sectioned_font_sizes, verify_direct_flow,
        verify_document_profile, verify_plain_flow,
    };
    use super::*;
    use crate::{opc::PackagePlan, xml::W};

    fn parse(name: &str, children: &str) -> Node {
        Node::parse(format!("<w:{name} xmlns:w='{W}'>{children}</w:{name}>").as_bytes()).unwrap()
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
                     <w:style w:styleId='Normal' w:default='1'><w:basedOn w:val='Base'/></w:style>",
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
            .put("word/settings.xml", parse("settings", "<w:mirrorMargins/>"))
            .unwrap();
        let bytes = PackagePlan::new(package).unwrap().to_bytes().unwrap();
        ImportedDocument::open(&bytes).unwrap()
    }

    fn main(body: &str) -> Node {
        parse("document", &format!("<w:body>{body}</w:body>"))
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
            let error = page_settings(&parse("settings", markup)).unwrap_err();
            assert!(error.contains(expected), "{markup}: {error}");
        }
    }
}
