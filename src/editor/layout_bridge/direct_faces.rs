use super::{
    Check, Children, ImportedDocument, Profile, ResolvedParagraphSizes, attrs, content,
    font_sizes::SizeResolver, verify_document_profile,
};
use crate::{
    Diagnostic, Result, Rule,
    ooxml::WordParts,
    xml::{Content, Node},
};

/// Resolve sizes and one effective face per original direct body paragraph in
/// the opt-in single-section profile.
///
/// Unqualified text uses `primary_name`. Names are compared exactly, without
/// normalization. `None` denotes the primary face, including for paragraphs
/// without text. The caller must validate alternate names against its catalog
/// and check that the selected face covers the text.
pub fn resolve_direct_font_faces(
    doc: &ImportedDocument,
    baseline: i32,
    primary_name: &str,
) -> Result<Vec<(ResolvedParagraphSizes, Option<String>)>> {
    let root = doc.package.word(&doc.main)?;
    let body = verify_document_profile(&root, Profile::DirectFontFaces)?;
    let styles = doc.style_part()?;
    let styles = styles.as_ref().map(|(_, root)| root);
    let mut resolver = SizeResolver::new(styles, baseline)?;
    resolver.verify_default_character_style(styles)?;
    body.elements()
        .enumerate()
        .filter(|(_, node)| node.name == "w:p")
        .map(|(index, paragraph)| {
            let location = format!("body block {index}");
            let sizes = resolver.paragraph(paragraph, &location)?;
            let face = paragraph_face(paragraph, primary_name).map_err(|message| {
                Diagnostic::new(Rule::UnsupportedProfile, message).at(&location)
            })?;
            Ok((sizes, face.map(str::to_owned)))
        })
        .collect()
}

pub(super) fn verify_declaration(fonts: &Node) -> Check {
    attrs(fonts, &["w:ascii", "w:hAnsi"])?;
    content(fonts, Children::Empty)?;
    if !fonts
        .get("w:ascii")
        .is_some_and(|name| !name.trim().is_empty() && fonts.get("w:hAnsi") == Some(name))
    {
        return Err("w:rFonts requires equal, nonempty w:ascii and w:hAnsi names".into());
    }
    Ok(())
}

fn paragraph_face<'a>(
    paragraph: &'a Node,
    primary_name: &str,
) -> std::result::Result<Option<&'a str>, String> {
    let mut effective = None;
    for run in paragraph.elements().filter(|node| node.name == "w:r") {
        // Empty text, formatting-only runs and breaks don't select a face.
        // Their declarations are still checked by the raw profile.
        if !run
            .elements()
            .filter(|node| node.name == "w:t")
            .any(|text| {
                text.children
                    .iter()
                    .any(|child| matches!(child, Content::Text(value) if !value.is_empty()))
            })
        {
            continue;
        }
        let alternate = run
            .child("w:rPr")
            .and_then(|props| props.child("w:rFonts"))
            .and_then(|fonts| fonts.get("w:ascii"))
            .filter(|&name| name != primary_name);
        if effective
            .replace(alternate)
            .is_some_and(|old| old != alternate)
        {
            return Err("mixed effective font faces in paragraph".into());
        }
    }
    Ok(effective.flatten())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{opc::PackagePlan, xml::W};

    fn document(body: &str, styles: &str) -> ImportedDocument {
        let mut package = ImportedDocument::open(include_bytes!("../../../assets/default.docx"))
            .unwrap()
            .package;
        for (part, root) in [
            (
                "document",
                format!("<w:document xmlns:w='{W}'><w:body>{body}</w:body></w:document>"),
            ),
            (
                "styles",
                format!("<w:styles xmlns:w='{W}'>{styles}</w:styles>"),
            ),
        ] {
            package
                .put(
                    format!("word/{part}.xml"),
                    Node::parse(root.as_bytes()).unwrap(),
                )
                .unwrap();
        }
        let bytes = PackagePlan::new(package).unwrap().to_bytes().unwrap();
        ImportedDocument::open(&bytes).unwrap()
    }

    fn reject(body: &str, styles: &str, message: &str) {
        let error = resolve_direct_font_faces(&document(body, styles), 640, "Primary").unwrap_err();
        assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
        assert!(error.to_string().contains(message), "{error}");
    }

    #[test]
    fn resolves_faces_and_sizes_in_original_paragraph_order() {
        let doc = document(
            "<w:p/>\
             <w:p><w:r><w:rPr><w:rFonts w:ascii='Primary' w:hAnsi='Primary'/></w:rPr><w:t>A</w:t></w:r>\
                 <w:r><w:t>B</w:t></w:r></w:p>\
             <w:p><w:r><w:rPr><w:rFonts w:ascii='primary' w:hAnsi='primary'/><w:sz w:val='26'/></w:rPr>\
                 <w:t>A</w:t><w:t>B</w:t></w:r>\
                 <w:r><w:t/><!-- no text --><w:br/></w:r>\
                 <w:r><w:rPr><w:rFonts w:ascii='Unused' w:hAnsi='Unused'/></w:rPr></w:r>\
                 <w:r><w:rPr><w:rFonts w:ascii='primary' w:hAnsi='primary'/></w:rPr><w:t>C</w:t></w:r></w:p>\
             <w:p><w:r><w:rPr><w:rFonts w:ascii='Unused' w:hAnsi='Unused'/></w:rPr><w:t/></w:r></w:p>\
             <w:sectPr/>",
            "<w:style w:styleId='Normal' w:type='paragraph' w:default='1'>\
                 <w:rPr><w:sz w:val='22'/></w:rPr></w:style>",
        );
        let resolved = resolve_direct_font_faces(&doc, 640, "Primary").unwrap();
        assert_eq!(
            resolved
                .iter()
                .map(|(sizes, face)| (
                    sizes.default_size,
                    sizes.run_sizes.as_slice(),
                    face.as_deref()
                ))
                .collect::<Vec<_>>(),
            [
                (704, &[][..], None),
                (704, &[704, 704][..], None),
                (704, &[832, 704, 704, 704][..], Some("primary")),
                (704, &[704][..], None),
            ],
        );
        assert!(super::super::resolve_font_sizes(&doc, 640).is_err());

        let doc = document(
            "<w:p><w:r><w:rPr><w:sz w:val='26'/></w:rPr><w:t>A</w:t></w:r></w:p>",
            "",
        );
        let mut resolved = resolve_direct_font_faces(&doc, 640, "Primary").unwrap();
        let (sizes, face) = resolved.pop().unwrap();
        assert!(resolved.is_empty());
        assert_eq!(face, None);
        assert_eq!(
            super::super::resolve_font_sizes(&doc, 640).unwrap(),
            [sizes]
        );
    }

    #[test]
    fn rejects_mixed_effective_faces() {
        let alternate =
            "<w:r><w:rPr><w:rFonts w:ascii='Alt' w:hAnsi='Alt'/></w:rPr><w:t>A</w:t></w:r>";
        let implicit = "<w:r><w:t>B</w:t></w:r>";
        let explicit_primary =
            "<w:r><w:rPr><w:rFonts w:ascii='Primary' w:hAnsi='Primary'/></w:rPr><w:t>B</w:t></w:r>";
        let another_alternate =
            "<w:r><w:rPr><w:rFonts w:ascii='Other' w:hAnsi='Other'/></w:rPr><w:t>B</w:t></w:r>";
        for (first, second) in [
            (alternate, implicit),
            (implicit, alternate),
            (alternate, explicit_primary),
            (alternate, another_alternate),
        ] {
            reject(
                &format!("<w:p>{first}{second}</w:p>"),
                "",
                "mixed effective font faces",
            );
        }
    }

    #[test]
    fn rejects_malformed_declarations_even_in_non_text_runs() {
        let valid = "<w:rFonts w:ascii='Alt' w:hAnsi='Alt'/>";
        for (props, message) in [
            ("<w:rFonts/>", "equal, nonempty"),
            ("<w:rFonts w:ascii='Alt'/>", "equal, nonempty"),
            ("<w:rFonts w:hAnsi='Alt'/>", "equal, nonempty"),
            ("<w:rFonts w:ascii='' w:hAnsi=''/>", "equal, nonempty"),
            ("<w:rFonts w:ascii=' ' w:hAnsi=' '/>", "equal, nonempty"),
            ("<w:rFonts w:ascii='Alt' w:hAnsi='alt'/>", "equal, nonempty"),
            (
                "<w:rFonts w:ascii='Alt' w:hAnsi='Alt'><w:sz/></w:rFonts>",
                "unsupported content in w:rFonts",
            ),
            (
                "<mc:AlternateContent xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'>\
                 <mc:Fallback><w:rFonts w:ascii='Alt' w:hAnsi='Alt'/></mc:Fallback></mc:AlternateContent>",
                "AlternateContent",
            ),
            (
                "<w:rFonts w:ascii='Alt' w:hAnsi='Alt'>Alt</w:rFonts>",
                "unsupported content in w:rFonts",
            ),
            (
                "<w:rFonts w:ascii='Alt' w:hAnsi='Alt' w:asciiTheme='majorHAnsi'/>",
                "attribute w:asciiTheme",
            ),
            (
                "<w:rFonts w:ascii='Alt' w:hAnsi='Alt' w:eastAsia='Alt'/>",
                "attribute w:eastAsia",
            ),
            (
                "<w:rFonts w:ascii='Alt' w:hAnsi='Alt' w:cs='Alt'/>",
                "attribute w:cs",
            ),
        ] {
            reject(
                &format!("<w:p><w:r><w:rPr>{props}</w:rPr></w:r></w:p>"),
                "",
                message,
            );
        }
        reject(
            &format!("<w:p><w:r><w:rPr>{valid}{valid}</w:rPr></w:r></w:p>"),
            "",
            "duplicate w:rFonts",
        );
        reject(
            &format!("<w:p><w:pPr><w:rPr>{valid}</w:rPr></w:pPr></w:p>"),
            "",
            "unsupported content in w:rPr",
        );
        reject(
            &format!("<w:p><w:r><w:t>A</w:t><w:rPr>{valid}</w:rPr></w:r></w:p>"),
            "",
            "misplaced w:rPr",
        );
        reject(
            "<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>A</w:t></w:r></w:p>",
            "",
            "unsupported paragraph property w:sectPr",
        );
    }

    #[test]
    fn rejects_inherited_faces_despite_direct_override() {
        let fonts = "<w:rFonts w:ascii='Alt' w:hAnsi='Alt'/>";
        let body = format!("<w:p><w:r><w:rPr>{fonts}</w:rPr><w:t>A</w:t></w:r></w:p>");
        for (styles, message) in [
            (
                format!(
                    "<w:docDefaults><w:rPrDefault><w:rPr>{fonts}</w:rPr></w:rPrDefault></w:docDefaults>"
                ),
                "unsupported inherited run property w:rFonts",
            ),
            (
                format!(
                    "<w:style w:styleId='Normal' w:type='paragraph' w:default='1'><w:basedOn w:val='Base'/></w:style>\
                         <w:style w:styleId='Base' w:type='paragraph'><w:rPr>{fonts}</w:rPr></w:style>"
                ),
                "unsupported inherited run property w:rFonts",
            ),
            (
                format!(
                    "<w:style w:styleId='DefaultParagraphFont' w:type='character' w:default='1'>\
                         <w:rPr>{fonts}</w:rPr></w:style>"
                ),
                "unsupported w:rFonts in w:rPr",
            ),
        ] {
            reject(&body, &styles, message);
        }
    }
}
