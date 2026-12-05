use super::{
    ImportedDocument, Profile, ResolvedParagraphSizes, ResolvedParagraphSpacing, SizeResolver,
    attrs, inline_page_breaks, sectioned, size_resolver, stories, theme, verify_document_profile,
};
use crate::{
    Diagnostic, Result, Rule,
    ooxml::WordParts,
    xml::{Content, Node},
};

/// Guarded face and size resolution for an original direct body paragraph.
#[derive(Debug, PartialEq, Eq)]
pub struct ResolvedDirectFontParagraph {
    pub sizes: ResolvedParagraphSizes,
    /// The paragraph's effective catalog name, or `None` for the named primary.
    pub face: Option<String>,
    /// The effective name came from the selected theme; verify index-zero
    /// face identity against the supplied font bytes, not just the slot label.
    pub theme_face: bool,
    /// Exact direct declarations, one per raw run (including non-text runs).
    pub run_fonts: Vec<Option<String>>,
    /// Effective spacing when using the inherited sectioned body profile.
    pub spacing: Option<ResolvedParagraphSpacing>,
    /// Raw inline index of a guarded trailing standalone page break, if any.
    pub trailing_page_break: Option<usize>,
}

/// Resolve sizes and one effective face per original direct body paragraph in
/// the opt-in single-section profile.
///
/// Run declarations override the selected paragraph style chain, which in turn
/// overrides the document default and then `primary_name`. A paragraph without
/// text keeps its inherited face. Names are compared exactly. The caller must
/// validate the effective face against its catalog and check text coverage.
pub fn resolve_direct_font_faces(
    doc: &ImportedDocument,
    baseline: i32,
    primary_name: &str,
) -> Result<Vec<ResolvedDirectFontParagraph>> {
    resolve_body_faces(doc, baseline, primary_name, Profile::DirectFontFaces).map(|(body, _)| body)
}

/// Resolve the same face and size cascade across original body paragraphs in
/// a sectioned document, with guarded story references. See
/// [`resolve_sectioned_direct_font_flow`] when composing physical stories.
pub fn resolve_sectioned_direct_font_faces(
    doc: &ImportedDocument,
    baseline: i32,
    primary_name: &str,
) -> Result<Vec<ResolvedDirectFontParagraph>> {
    resolve_sectioned_direct_font_flow(doc, baseline, primary_name).map(|(body, _)| body)
}

/// Resolve the guarded sectioned body and the relationship-selected even-page
/// story switch. The caller must compose eligible effective stories separately
/// and validate section geometry, transitions and body catalog membership.
/// Apply each paragraph's effective spacing, if present, only to body flow.
/// Inherited complex-script sizes are validated but unused in the guarded
/// printable-ASCII paragraphs; the Latin size cascade is unchanged.
/// For the guarded inherited language tuple, callers must shape those
/// paragraphs using the resolved Latin language, not ignore the declaration.
/// For the guarded inherited theme tuple, callers must verify the exact
/// supplied face's family before using it.
pub fn resolve_sectioned_direct_font_flow(
    doc: &ImportedDocument,
    baseline: i32,
    primary_name: &str,
) -> Result<(Vec<ResolvedDirectFontParagraph>, bool)> {
    resolve_body_faces(
        doc,
        baseline,
        primary_name,
        Profile::SectionedDirectFontFaces,
    )
}

fn resolve_body_faces(
    doc: &ImportedDocument,
    baseline: i32,
    primary_name: &str,
    profile: Profile,
) -> Result<(Vec<ResolvedDirectFontParagraph>, bool)> {
    let root = doc.package.word(&doc.main)?;
    let body = verify_document_profile(&root, profile)?;
    let (breaks, even_stories) = if profile.allows_sections() {
        let breaks = inline_page_breaks::collect(body)?;
        let even_stories =
            sectioned::verify_settings(doc, profile, false, !breaks.is_empty(), false)?;
        stories::verify_references(doc, body)?;
        (breaks, even_stories)
    } else {
        (Vec::new(), false)
    };
    let styles = doc.style_part()?;
    let styles = styles.as_ref().map(|(_, root)| root);
    let mut resolver = size_resolver(doc, styles, baseline, profile)?;
    resolver.verify_default_character_style(styles)?;
    let theme = theme::MinorLatin::new(doc, &doc.main);
    let paragraphs: Vec<_> = body
        .elements()
        .enumerate()
        .filter(|(_, node)| node.name == "w:p")
        .map(|(index, paragraph)| {
            let location = format!("body block {index}");
            let mut resolved = resolve_paragraph(
                &mut resolver,
                paragraph,
                &location,
                primary_name,
                profile,
                &theme,
                false,
            )?;
            resolved.trailing_page_break = breaks
                .binary_search_by_key(&index, |&(body, _)| body)
                .ok()
                .map(|slot| breaks[slot].1);
            Ok(resolved)
        })
        .collect::<Result<_>>()?;
    if !breaks.is_empty() && paragraphs.iter().any(|p| p.spacing.is_some()) {
        return Err(Diagnostic::new(
            Rule::UnsupportedProfile,
            "unsupported inherited spacing interaction with trailing page breaks",
        )
        .into());
    }
    Ok((paragraphs, even_stories))
}

pub(super) fn resolve_paragraph<'a>(
    resolver: &mut SizeResolver<'a>,
    paragraph: &'a Node,
    location: &str,
    primary_name: &str,
    profile: Profile,
    theme: &theme::MinorLatin<'_>,
    inherited_header_spacing: bool,
) -> Result<ResolvedDirectFontParagraph> {
    let unsupported =
        |message: String| Diagnostic::new(Rule::UnsupportedProfile, message).at(location);
    let (sizes, inherited, spacing) = if matches!(profile, Profile::SectionedDirectFontFaces) {
        resolver.sectioned_named_body_paragraph(paragraph, location)?
    } else if inherited_header_spacing {
        let (sizes, inherited, spacing) =
            resolver.guarded_inherited_paragraph(paragraph, location)?;
        (sizes, inherited, Some(spacing))
    } else {
        // Primary-face stories share the catalog, but not body spacing geometry.
        let (sizes, inherited) = resolver.paragraph_with_inherited_face(paragraph, location)?;
        (sizes, inherited, None)
    };
    if inherited.minor_theme_latin
        || inherited.has_inactive_slots
        || inherited.has_complex_size
        || sizes.language.is_some()
    {
        let property = if inherited.minor_theme_latin {
            "inherited theme font requires"
        } else if inherited.has_inactive_slots {
            "inherited non-Latin font slots require"
        } else if inherited.has_complex_size {
            "inherited w:szCs requires"
        } else {
            "inherited w:lang requires"
        };
        verify_ascii_text(paragraph, property).map_err(unsupported)?;
    }
    let inherited_name = if inherited.minor_theme_latin {
        if inherited.latin.is_some()
            || paragraph.elements().any(|run| {
                run.name == "w:r"
                    && run
                        .child("w:rPr")
                        .and_then(|p| p.child("w:rFonts"))
                        .is_some()
            })
        {
            return Err(unsupported(
                "unsupported mixed inherited theme and literal font declarations".into(),
            )
            .into());
        }
        theme.face().map_err(unsupported)?
    } else {
        inherited.latin.unwrap_or(primary_name)
    };
    let (face, run_fonts) = paragraph_faces(paragraph, inherited_name)
        .map_err(|message| unsupported(message.into()))?;
    Ok(ResolvedDirectFontParagraph {
        sizes,
        face: (face != primary_name).then(|| face.to_owned()),
        theme_face: inherited.minor_theme_latin,
        run_fonts,
        spacing,
        trailing_page_break: None,
    })
}

pub(super) fn declaration(fonts: &Node) -> std::result::Result<&str, String> {
    attrs(fonts, &["w:ascii", "w:hAnsi"])?;
    latin_pair(fonts)
}

pub(super) fn inherited_with_inactive_slots(
    fonts: &Node,
) -> std::result::Result<(&str, bool), String> {
    attrs(fonts, &["w:ascii", "w:hAnsi", "w:eastAsia", "w:cs"])?;
    let latin = latin_pair(fonts)?;
    let mut has_inactive_slots = false;
    for key in ["w:eastAsia", "w:cs"] {
        if let Some(name) = fonts.get(key) {
            if name.trim().is_empty() {
                return Err(format!("w:rFonts requires a nonempty {key} name"));
            }
            has_inactive_slots = true;
        }
    }
    Ok((latin, has_inactive_slots))
}

fn latin_pair(fonts: &Node) -> std::result::Result<&str, String> {
    if !fonts.children.is_empty() {
        return Err("unsupported content in w:rFonts".into());
    }
    fonts
        .get("w:ascii")
        .filter(|&name| !name.trim().is_empty() && fonts.get("w:hAnsi") == Some(name))
        .ok_or_else(|| "w:rFonts requires equal, nonempty w:ascii and w:hAnsi names".into())
}

fn verify_ascii_text(paragraph: &Node, property: &str) -> std::result::Result<(), String> {
    // The raw profile excludes script-forcing run and paragraph-mark
    // formatting. Printable ASCII selects only the Latin face, size and
    // language; the East Asian and bidi language slots are not consulted.
    // Ordinary line breaks and empty rows do not contribute script text.
    // Do not guess routing for any other text, even if the font covers it.
    for run in paragraph.elements().filter(|node| node.name == "w:r") {
        for text in run.elements().filter(|node| node.name == "w:t") {
            for item in &text.children {
                if let Content::Text(value) = item
                    && let Some(ch) = value.chars().find(|ch| !matches!(ch, ' '..='~'))
                {
                    return Err(format!(
                        "unsupported text character U+{:04X}: {property} printable ASCII",
                        u32::from(ch)
                    ));
                }
            }
        }
    }
    Ok(())
}

fn paragraph_faces<'a>(
    paragraph: &'a Node,
    inherited: &'a str,
) -> std::result::Result<(&'a str, Vec<Option<String>>), &'static str> {
    let mut effective = None;
    let mut has_text = false;
    let mut run_fonts = Vec::new();
    for run in paragraph.elements().filter(|node| node.name == "w:r") {
        // Keep non-contributing declarations for the raw/typed join, but do
        // not let them select the paragraph's font.
        let declared = run
            .child("w:rPr")
            .and_then(|props| props.child("w:rFonts"))
            .and_then(|fonts| fonts.get("w:ascii"));
        run_fonts.push(declared.map(str::to_owned));
        let text = run.elements().any(|child| {
            child.name == "w:t"
                && child
                    .children
                    .iter()
                    .any(|content| matches!(content, Content::Text(value) if !value.is_empty()))
        });
        has_text |= text;
        let line_break = run.elements().any(|child| {
            child.name == "w:cr"
                || (child.name == "w:br"
                    && matches!(child.get("w:type"), None | Some("textWrapping")))
        });
        let face = declared.unwrap_or(inherited);
        if (text || line_break) && effective.replace(face).is_some_and(|old| old != face) {
            return Err("mixed effective font faces in paragraph");
        }
    }
    let face = effective.unwrap_or(inherited);
    if !has_text && face != inherited {
        return Err("ordinary line break changes the inherited font face");
    }
    Ok((face, run_fonts))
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
    fn sectioned_logical_start_requires_a_direct_inactive_bidi_switch() {
        for (bidi, accepted) in [
            ("<w:bidi w:val='0'/>", true),
            ("<w:bidi w:val='false'/>", true),
            ("<w:bidi w:val='off'/>", true),
            ("", false),
            ("<w:bidi/>", false),
            ("<w:bidi w:val='1'/>", false),
            ("<w:bidi w:val='False'/>", false),
            ("<w:bidi w:val='0' w:extra='1'/>", false),
            ("<w:bidi w:val='0'><w:r/></w:bidi>", false),
            ("<w:bidi w:val='0'/><w:bidi w:val='0'/>", false),
        ] {
            let doc = document(
                &format!(
                    "<w:p><w:pPr>{bidi}<w:jc w:val='start'/></w:pPr><w:r><w:t>A</w:t></w:r></w:p>"
                ),
                "",
            );
            assert_eq!(
                resolve_sectioned_direct_font_faces(&doc, 640, "Primary").is_ok(),
                accepted,
                "{bidi}"
            );
            assert!(resolve_direct_font_faces(&doc, 640, "Primary").is_err());
        }
    }

    #[test]
    fn resolves_faces_and_sizes_in_original_paragraph_order() {
        let doc = document(
            "<w:p/>\
             <w:p><w:r><w:rPr><w:rFonts w:ascii='Primary' w:hAnsi='Primary'/></w:rPr><w:t>A</w:t></w:r>\
                 <w:r><w:t>B</w:t></w:r></w:p>\
             <w:p><w:r><w:rPr><w:rFonts w:ascii='primary' w:hAnsi='primary'/><w:sz w:val='26'/></w:rPr>\
                 <w:t>A</w:t><w:t>B</w:t></w:r>\
                 <w:r><w:t/><!-- no text --></w:r>\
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
                .map(|ResolvedDirectFontParagraph { sizes, face, .. }| (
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
        assert_eq!(
            resolved
                .iter()
                .map(|p| p.run_fonts.iter().map(Option::as_deref).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            [
                vec![],
                vec![Some("Primary"), None],
                vec![Some("primary"), None, Some("Unused"), Some("primary")],
                vec![Some("Unused")],
            ],
        );
        assert!(super::super::resolve_font_sizes(&doc, 640).is_err());

        let doc = document(
            "<w:p><w:r><w:rPr><w:sz w:val='26'/></w:rPr><w:t>A</w:t></w:r></w:p>",
            "",
        );
        let mut resolved = resolve_direct_font_faces(&doc, 640, "Primary").unwrap();
        let ResolvedDirectFontParagraph {
            sizes,
            face,
            run_fonts,
            ..
        } = resolved.pop().unwrap();
        assert!(resolved.is_empty());
        assert_eq!(face, None);
        assert_eq!(run_fonts, [None]);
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
    fn resolves_document_and_paragraph_style_faces_in_cascade_order() {
        let styles = "\
            <w:docDefaults><w:rPrDefault><w:rPr>\
                <w:rFonts w:ascii='Document' w:hAnsi='Document'/><w:sz w:val='21'/>\
            </w:rPr></w:rPrDefault></w:docDefaults>\
            <w:style w:styleId='Normal' w:type='paragraph' w:default='1'><w:basedOn w:val='Base'/></w:style>\
            <w:style w:styleId='Base' w:type='paragraph'><w:rPr>\
                <w:rFonts w:ascii='Base' w:hAnsi='Base'/><w:sz w:val='24'/></w:rPr></w:style>\
            <w:style w:styleId='Leaf' w:type='paragraph'><w:basedOn w:val='Base'/>\
                <w:rPr><w:rFonts w:ascii='Leaf' w:hAnsi='Leaf'/></w:rPr></w:style>\
            <w:style w:styleId='Independent' w:type='paragraph'/>\
            <w:style w:styleId='Unused' w:type='paragraph'><w:rPr><w:rFonts/></w:rPr></w:style>";
        let doc = document(
            "<w:p><w:r><w:t>A</w:t></w:r>\
                 <w:r><w:rPr><w:rFonts w:ascii='Base' w:hAnsi='Base'/></w:rPr><w:t>B</w:t></w:r></w:p>\
             <w:p><w:pPr><w:pStyle w:val='Leaf'/></w:pPr></w:p>\
             <w:p><w:pPr><w:pStyle w:val='Leaf'/></w:pPr>\
                 <w:r><w:rPr><w:rFonts w:ascii='Primary' w:hAnsi='Primary'/><w:sz w:val='26'/></w:rPr>\
                     <w:t>Override</w:t></w:r></w:p>\
             <w:p><w:pPr><w:pStyle w:val='Independent'/></w:pPr>\
                 <w:r><w:rPr><w:rFonts w:ascii='Unused' w:hAnsi='Unused'/></w:rPr><w:t/></w:r></w:p>",
            styles,
        );
        let resolved = resolve_direct_font_faces(&doc, 640, "Primary").unwrap();
        assert_eq!(
            resolved
                .iter()
                .map(|p| (
                    p.face.as_deref(),
                    p.sizes.default_size,
                    p.sizes.run_sizes.as_slice()
                ))
                .collect::<Vec<_>>(),
            [
                (Some("Base"), 768, &[768, 768][..]),
                (Some("Leaf"), 768, &[][..]),
                (None, 768, &[832][..]),
                (Some("Document"), 672, &[672][..]),
            ],
        );
        assert_eq!(resolved[2].run_fonts, [Some("Primary".into())]);
        assert_eq!(resolved[3].run_fonts, [Some("Unused".into())]);
        assert!(
            super::super::resolve_font_sizes(&document("<w:p/>", styles), 640)
                .unwrap_err()
                .to_string()
                .contains("unsupported inherited run property w:rFonts")
        );
    }

    #[test]
    fn rejects_malformed_overridden_faces_and_default_character_faces() {
        let fonts = "<w:rFonts w:ascii='Alt' w:hAnsi='Alt'/>";
        let body = format!("<w:p><w:r><w:rPr>{fonts}</w:rPr><w:t>A</w:t></w:r></w:p>");
        for (styles, message) in [
            (
                "<w:docDefaults><w:rPrDefault><w:rPr>\
                    <w:rFonts w:ascii='Alt' w:hAnsi='Other'/></w:rPr></w:rPrDefault></w:docDefaults>"
                    .into(),
                "equal, nonempty",
            ),
            (
                format!(
                    "<w:docDefaults><w:rPrDefault><w:rPr>{fonts}{fonts}</w:rPr></w:rPrDefault></w:docDefaults>"
                ),
                "duplicate w:rFonts",
            ),
            (
                format!(
                    "<w:style w:styleId='Normal' w:type='paragraph' w:default='1'><w:basedOn w:val='Base'/>\
                        <w:rPr>{fonts}</w:rPr></w:style>\
                     <w:style w:styleId='Base' w:type='paragraph'><w:rPr>\
                        <w:rFonts w:ascii='Alt' w:hAnsi='Alt' w:hAnsiTheme='minorHAnsi'/></w:rPr></w:style>"
                ),
                "attribute w:hAnsiTheme",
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

    #[test]
    fn rejects_invalid_style_chains_despite_direct_override() {
        let body = "<w:p><w:pPr><w:pStyle w:val='Leaf'/></w:pPr>\
            <w:r><w:rPr><w:rFonts w:ascii='Primary' w:hAnsi='Primary'/></w:rPr><w:t>A</w:t></w:r></w:p>";
        let leaf = "<w:style w:styleId='Leaf'><w:basedOn w:val='Base'/>\
            <w:rPr><w:rFonts w:ascii='Alt' w:hAnsi='Alt'/></w:rPr></w:style>";
        for (base, message) in [
            ("", "missing paragraph style"),
            (
                "<w:style w:styleId='Base' w:type='character'/>",
                "expected a paragraph style",
            ),
            (
                "<w:style w:styleId='Base'><w:basedOn w:val='Leaf'/></w:style>",
                "cyclic paragraph style basedOn chain",
            ),
            (
                "<w:style w:styleId='Base'/><w:style w:styleId='Base'/>",
                "duplicate active style ID",
            ),
        ] {
            reject(body, &format!("{leaf}{base}"), message);
        }
    }

    #[test]
    fn ordinary_breaks_must_agree_with_the_paragraph_face() {
        let styles = "<w:docDefaults><w:rPrDefault><w:rPr>\
            <w:rFonts w:ascii='Alt' w:hAnsi='Alt'/></w:rPr></w:rPrDefault></w:docDefaults>";
        let primary = "<w:rPr><w:rFonts w:ascii='Primary' w:hAnsi='Primary'/></w:rPr>";
        for inline in ["<w:br/>", "<w:br w:type='textWrapping'/>", "<w:cr/>"] {
            let doc = document(
                &format!(
                    "<w:p><w:r>{inline}</w:r></w:p>\
                     <w:p><w:r>{primary}<w:t>A</w:t></w:r><w:r>{primary}{inline}</w:r></w:p>"
                ),
                styles,
            );
            let resolved = resolve_direct_font_faces(&doc, 640, "Primary").unwrap();
            assert_eq!(resolved[0].face.as_deref(), Some("Alt"));
            assert_eq!(resolved[1].face, None);
            reject(
                &format!("<w:p><w:r>{primary}<w:t>A</w:t></w:r><w:r>{inline}</w:r></w:p>"),
                styles,
                "mixed effective font faces",
            );
            reject(
                &format!("<w:p><w:r>{primary}{inline}</w:r></w:p>"),
                styles,
                "ordinary line break changes the inherited font face",
            );
        }
    }

    #[test]
    fn sectioned_faces_reject_mixed_fonts_and_theme_attributes_after_a_boundary() {
        let alternate =
            "<w:r><w:rPr><w:rFonts w:ascii='Alt' w:hAnsi='Alt'/></w:rPr><w:t>A</w:t></w:r>";
        let theme = "<w:r><w:rPr><w:rFonts w:ascii='Alt' w:hAnsi='Alt' w:asciiTheme='minorHAnsi'/></w:rPr><w:t>A</w:t></w:r>";
        for (second, expected) in [
            (
                format!("{alternate}<w:r><w:t>B</w:t></w:r>"),
                "mixed effective font faces",
            ),
            (theme.into(), "attribute w:asciiTheme"),
        ] {
            let doc = document(
                &format!("<w:p><w:pPr><w:sectPr/></w:pPr></w:p><w:p>{second}</w:p><w:sectPr/>"),
                "",
            );
            let error = resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap_err();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
            let error = error.to_string();
            assert!(
                error.contains("body block 1") && error.contains(expected),
                "{error}"
            );
        }
    }

    #[test]
    fn inherited_complex_size_does_not_enable_script_switches_or_other_profiles() {
        let size = "<w:szCs w:val='90'/>";
        let defaults = |properties: &str| {
            format!(
                "<w:docDefaults><w:rPrDefault><w:rPr>{properties}</w:rPr></w:rPrDefault></w:docDefaults>"
            )
        };
        let body = "<w:p><w:r><w:t>A</w:t></w:r></w:p><w:sectPr/>";
        let doc = document(body, &defaults(size));
        assert!(resolve_sectioned_direct_font_faces(&doc, 768, "Primary").is_ok());
        assert!(resolve_direct_font_faces(&doc, 768, "Primary").is_err());
        assert!(super::super::resolve_font_sizes(&doc, 768).is_err());
        for (flag, name) in [
            ("<w:cs/>", "w:cs"),
            ("<w:rtl/>", "w:rtl"),
            (size, "w:szCs"),
            ("<w:lang w:bidi='ar-SA'/>", "w:lang"),
        ] {
            let direct = format!("<w:p><w:r><w:rPr>{flag}</w:rPr><w:t>A</w:t></w:r></w:p>");
            let doc = document(&direct, &defaults(size));
            let error = resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap_err();
            assert!(
                error.to_string().contains(&format!("unsupported {name}")),
                "{error}"
            );
        }
        for (properties, expected) in [
            (
                format!("{size}<w:lang w:bidi='ar-SA'/>"),
                "inherited w:lang requires exactly",
            ),
            (
                format!("{size}<w:cs/>"),
                "unsupported inherited run property w:cs",
            ),
            (
                format!("{size}<w:rtl/>"),
                "unsupported inherited run property w:rtl",
            ),
            (
                format!("<w:rFonts w:asciiTheme='minorHAnsi'/>{size}"),
                "requires the exact minor Latin theme tuple",
            ),
            (format!("{size}{size}"), "duplicate w:szCs"),
            (
                "<w:szCs w:val='0'/>".into(),
                "w:szCs requires a positive half-point integer",
            ),
            (
                "<w:szCs w:val='67108864'/>".into(),
                "w:szCs requires a positive half-point integer",
            ),
            (
                "<w:szCs w:val='90' w:extra='1'/>".into(),
                "unsupported w:szCs attribute w:extra",
            ),
            (
                "<w:szCs w:val='90'><w:r/></w:szCs>".into(),
                "unsupported w:r in w:szCs",
            ),
        ] {
            let error = resolve_sectioned_direct_font_faces(
                &document(body, &defaults(&properties)),
                768,
                "Primary",
            )
            .unwrap_err();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn inherited_language_is_an_exact_named_section_contract() {
        use super::super::LatinLanguage;

        let body = "<w:p><w:r><w:t>A</w:t></w:r></w:p>";
        let lang = "<w:lang w:val='en-US' w:eastAsia='en-US' w:bidi='ar-SA'/>";
        let defaults = |properties: &str| {
            format!(
                "<w:docDefaults><w:rPrDefault><w:rPr>{properties}</w:rPr></w:rPrDefault></w:docDefaults>"
            )
        };
        let doc = document(body, &defaults(lang));
        assert_eq!(
            resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap()[0]
                .sizes
                .language,
            Some(LatinLanguage::EnUs)
        );
        for result in [
            resolve_direct_font_faces(&doc, 768, "Primary").map(|_| ()),
            super::super::resolve_font_sizes(&doc, 768).map(|_| ()),
            super::super::resolve_sectioned_font_sizes(&doc, 768).map(|_| ()),
        ] {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("unsupported inherited run property w:lang")
            );
        }
        for (markup, expected) in [
            (format!("{lang}{lang}"), "duplicate w:lang"),
            (lang.replace("en-US", "en-GB"), "requires exactly"),
            (lang.replace("en-US", "en-us"), "requires exactly"),
            (lang.replace(" w:eastAsia='en-US'", ""), "requires exactly"),
            (lang.replace("ar-SA", "he-IL"), "requires exactly"),
            (lang.replace("/>", " w:extra='1'/>"), "attribute w:extra"),
            (
                lang.replace("/>", "><w:r/></w:lang>"),
                "unsupported w:r in w:lang",
            ),
        ] {
            let doc = document(body, &defaults(&markup));
            let error = resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap_err();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
            assert!(error.to_string().contains(expected), "{error}");
        }
        let direct = body.replace("<w:t>", &format!("<w:rPr>{lang}</w:rPr><w:t>"));
        for (body, expected) in [
            (direct, "unsupported w:lang"),
            (
                body.replace("<w:t>", "<w:rPr><w:cs/></w:rPr><w:t>"),
                "unsupported w:cs",
            ),
            (
                body.replace(">A<", ">é<"),
                "inherited w:lang requires printable ASCII",
            ),
            (
                body.replace(">A<", ">\u{ad}<"),
                "inherited w:lang requires printable ASCII",
            ),
        ] {
            let error = resolve_sectioned_direct_font_faces(
                &document(&body, &defaults(lang)),
                768,
                "Primary",
            )
            .unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn named_inherited_spacing_does_not_enable_partial_theme_or_trailing_break_combinations() {
        let inherited = "<w:pPrDefault><w:pPr><w:spacing w:after='200' w:line='276' w:lineRule='auto'/>\
                         </w:pPr></w:pPrDefault>";
        let defaults = format!(
            "<w:docDefaults>{inherited}<w:rPrDefault><w:rPr>\
                <w:rFonts w:asciiTheme='minorHAnsi' w:hAnsiTheme='minorHAnsi'/>\
                </w:rPr></w:rPrDefault></w:docDefaults>"
        );
        let error = resolve_sectioned_direct_font_faces(
            &document("<w:p><w:r><w:t>A</w:t></w:r></w:p><w:sectPr/>", &defaults),
            768,
            "Primary",
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("requires the exact minor Latin theme tuple"),
            "{error}"
        );

        let styles =
            "<w:style w:styleId='Spaced'><w:pPr><w:spacing w:after='10'/></w:pPr></w:style>";
        let body = "<w:p><w:pPr><w:pStyle w:val='Spaced'/></w:pPr><w:r><w:t>A</w:t></w:r></w:p>\
                    <w:p><w:r><w:t>B</w:t></w:r><w:r><w:br w:type='page'/></w:r></w:p>\
                    <w:p><w:r><w:t>C</w:t></w:r></w:p><w:sectPr/>";
        let error = resolve_sectioned_direct_font_faces(&document(body, styles), 768, "Primary")
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "unsupported inherited spacing interaction with trailing page breaks"
        );
    }

    #[test]
    fn inherited_theme_does_not_guess_literal_precedence_or_script_routing() {
        let themed = "<w:rFonts w:asciiTheme='minorHAnsi' w:hAnsiTheme='minorHAnsi' \
            w:eastAsiaTheme='minorEastAsia' w:cstheme='minorBidi'/>";
        let literal = "<w:rFonts w:ascii='Cambria' w:hAnsi='Cambria'/>";
        let run = |props: &str| format!("<w:rPr>{props}</w:rPr>");
        let defaults = |props: &str| {
            format!(
                "<w:docDefaults><w:rPrDefault>{}</w:rPrDefault></w:docDefaults>",
                run(props)
            )
        };
        let style = |props: &str| {
            format!(
                "<w:style w:styleId='Normal' w:default='1'>{}</w:style>",
                run(props)
            )
        };
        for (styles, direct) in [
            (defaults(themed), run(literal)),
            (
                format!("{}{}", defaults(themed), style(literal)),
                String::new(),
            ),
            (
                format!("{}{}", defaults(literal), style(themed)),
                String::new(),
            ),
        ] {
            let doc = document(
                &format!("<w:p><w:r>{direct}<w:t>A</w:t></w:r></w:p>"),
                &styles,
            );
            let error = resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("mixed inherited theme and literal font"),
                "{error}"
            );
        }
        for (replacement, expected) in [
            (
                ("minorHAnsi", "majorHAnsi"),
                "exact minor Latin theme tuple",
            ),
            (("/>", " w:hint='eastAsia'/>"), "attribute w:hint"),
        ] {
            let doc = document(
                "<w:p><w:r><w:t>A</w:t></w:r></w:p>",
                &defaults(&themed.replace(replacement.0, replacement.1)),
            );
            let error = resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn inactive_slots_are_inherited_by_selected_ascii_paragraphs_only() {
        let style = "<w:style w:type='paragraph' w:styleId='Base'><w:rPr>\
                     <w:rFonts w:ascii='Alt' w:hAnsi='Alt' w:eastAsia='Unused'/>\
                     </w:rPr></w:style>\
                     <w:style w:type='paragraph' w:styleId='Leaf'><w:basedOn w:val='Base'/>\
                     <w:rPr><w:rFonts w:ascii='Primary' w:hAnsi='Primary'/></w:rPr></w:style>";
        let body = |text: &str| {
            format!(
                "<w:p><w:r><w:t>é</w:t></w:r></w:p>\
                 <w:p><w:pPr><w:pStyle w:val='Leaf'/></w:pPr>\
                 <w:r><w:t>{text}</w:t><w:br/><w:t>B</w:t></w:r></w:p>"
            )
        };
        let ascii = body("A");
        let doc = document(&ascii, style);
        let resolved = resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap();
        assert!(resolved.iter().all(|paragraph| paragraph.face.is_none()));
        reject(&ascii, style, "attribute w:eastAsia");

        let doc = document(&body("é"), style);
        let err = resolve_sectioned_direct_font_faces(&doc, 768, "Primary").unwrap_err();
        assert_eq!(err.rule(), Some(Rule::UnsupportedProfile));
        assert!(
            err.to_string()
                .contains("body block 1: unsupported text character U+00E9")
        );
    }

    #[test]
    fn inactive_slot_allowlist_does_not_admit_mixed_theme_hint_or_explicit_routing() {
        let resolve = |body: &str, style: &str| {
            let err = resolve_sectioned_direct_font_faces(&document(body, style), 768, "Primary")
                .unwrap_err();
            assert_eq!(err.rule(), Some(Rule::UnsupportedProfile));
            err.to_string()
        };
        let paragraph = "<w:p><w:r><w:t>A</w:t></w:r></w:p>";
        let pair = "w:ascii='Alt' w:hAnsi='Alt'";
        let style = |attrs: &str| {
            format!(
                "<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts {attrs}/>\
                 </w:rPr></w:rPrDefault></w:docDefaults>"
            )
        };
        for (attrs, expected) in [
            (format!("{pair} w:eastAsia=' '"), "nonempty w:eastAsia name"),
            (format!("{pair} w:cs=''"), "nonempty w:cs name"),
            (
                format!("{pair} w:eastAsiaTheme='minorEastAsia'"),
                "attribute w:ascii",
            ),
            (format!("{pair} w:cstheme='minorBidi'"), "attribute w:ascii"),
            (format!("{pair} w:hint='eastAsia'"), "attribute w:hint"),
            (
                "w:eastAsia='Unused' w:cs='Unused'".into(),
                "equal, nonempty",
            ),
        ] {
            let error = resolve(paragraph, &style(&attrs));
            assert!(error.contains(expected), "{error}");
        }
        let styles = style(&format!("{pair} w:cs='Unused'"));
        for (props, expected) in [
            ("<w:rtl/>".into(), "unsupported w:rtl"),
            ("<w:cs/>".into(), "unsupported w:cs"),
            (
                format!("<w:rFonts {pair} w:cs='Unused'/>"),
                "attribute w:cs",
            ),
        ] {
            let body = format!("<w:p><w:r><w:rPr>{props}</w:rPr><w:t>A</w:t></w:r></w:p>");
            let error = resolve(&body, &styles);
            assert!(error.contains(expected), "{error}");
        }
    }
}
