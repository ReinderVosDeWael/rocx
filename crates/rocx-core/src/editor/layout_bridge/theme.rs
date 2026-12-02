//! One guarded Word theme-font route, not a general DrawingML resolver.

use std::{cell::OnceCell, collections::BTreeSet};

use super::{Children, ImportedDocument, Part, attrs, content, sectioned, unique_properties};
use crate::{editor::resource_fields::unique, xml::Node};

const SLOTS: [(&str, &str); 4] = [
    ("w:asciiTheme", "minorHAnsi"),
    ("w:hAnsiTheme", "minorHAnsi"),
    ("w:eastAsiaTheme", "minorEastAsia"),
    ("w:cstheme", "minorBidi"),
];

pub(super) fn uses_font_slots(fonts: &Node) -> bool {
    SLOTS.iter().any(|&(key, _)| fonts.get(key).is_some())
}

pub(super) fn verify_font_slots(fonts: &Node) -> Result<(), String> {
    // In particular, do not guess about hints, partial pairs, or the
    // precedence of a theme slot and a literal slot in the same element.
    attrs(fonts, &SLOTS.map(|(key, _)| key))?;
    if !fonts.children.is_empty() || SLOTS.iter().any(|&(key, val)| fonts.get(key) != Some(val)) {
        return Err("inherited theme w:rFonts requires the exact minor Latin theme tuple".into());
    }
    Ok(())
}

pub(super) struct MinorLatin<'a> {
    doc: &'a ImportedDocument,
    owner: &'a str,
    resolved: OnceCell<Result<String, String>>,
}

impl<'a> MinorLatin<'a> {
    pub(super) fn new(doc: &'a ImportedDocument, owner: &'a str) -> Self {
        Self {
            doc,
            owner,
            resolved: OnceCell::new(),
        }
    }

    pub(super) fn face(&self) -> Result<&str, String> {
        self.resolved
            .get_or_init(|| self.resolve())
            .as_deref()
            .map_err(Clone::clone)
    }

    fn resolve(&self) -> Result<String, String> {
        let pkg = &self.doc.package;
        let main = &self.doc.main;
        let check = |error: crate::Error| error.to_string();
        if !pkg
            .relationships(main, "themeOverride")
            .map_err(check)?
            .is_empty()
            || (self.owner != main
                && (!pkg
                    .relationships(self.owner, "themeOverride")
                    .map_err(check)?
                    .is_empty()
                    || !pkg
                        .relationships(self.owner, "theme")
                        .map_err(check)?
                        .is_empty()))
        {
            return Err("unsupported theme override or story theme relationship".into());
        }
        let part = |kind, mime| -> Result<Option<Node>, String> {
            if pkg.relationships(main, kind).map_err(check)?.len() > 1 {
                return Err(format!("ambiguous {kind} relationship"));
            }
            let Some((_, path)) = pkg.related(main, kind).map_err(check)? else {
                return Ok(None);
            };
            if pkg.content_type_for(&path).map_err(check)?.as_deref() != Some(mime) {
                return Err(format!("invalid {kind} content type"));
            }
            // Theme and font table are small catalog resources. In addition
            // to the OPC and XML parser limits, bound work per story resolver.
            if pkg
                .parts
                .get(&path)
                .is_none_or(|bytes| bytes.len() > 64 * 1024)
            {
                return Err(format!("{kind} part missing or exceeds 64 KiB"));
            }
            pkg.xml(&path).map(Some).map_err(check)
        };
        let root = part(
            "theme",
            "application/vnd.openxmlformats-officedocument.theme+xml",
        )?
        .ok_or("missing main-part theme relationship")?;
        let face = minor_face(&root)?;

        if let Some((_, settings)) = Part::Settings.load(pkg, main).map_err(check)? {
            if let Some(langs) = unique(&settings, "w:themeFontLang").map_err(check)? {
                attrs(langs, &["w:val", "w:eastAsia"])?;
                content(langs, Children::Empty)?;
                if langs.get("w:val") != Some("en-US") || langs.get("w:eastAsia") != Some("ja-JP") {
                    return Err(
                        "unsupported w:themeFontLang for inherited minor Latin theme font".into(),
                    );
                }
            }
            if let Some(link) = unique(&settings, "w:linkStyles").map_err(check)? {
                sectioned::inactive_switch(link, "setting")?;
            }
        }
        if let Some(table) = part(
            "fontTable",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml",
        )? {
            if table.name != "w:fonts" {
                return Err("invalid fontTable root".into());
            }
            children(&table, &["w:font"])?;
            for font in table.elements() {
                // Font substitution and embedded or compatibility-wrapped
                // font declarations are outside this caller-bytes profile.
                children(
                    font,
                    &[
                        "w:panose1",
                        "w:charset",
                        "w:family",
                        "w:notTrueType",
                        "w:pitch",
                        "w:sig",
                    ],
                )?;
                for property in font.elements() {
                    content(property, Children::Empty)?;
                }
            }
        }
        Ok(face.to_owned())
    }
}

fn minor_face(root: &Node) -> Result<&str, String> {
    if root.name != "a:theme" {
        return Err("expected DrawingML a:theme root".into());
    }
    attrs(root, &["name"])?;
    children(
        root,
        &[
            "a:themeElements",
            "a:objectDefaults",
            "a:extraClrSchemeLst",
            "a:custClrLst",
        ],
    )?;
    unique_properties(root)?;
    let elements = required(root, "a:themeElements")?;
    attrs(elements, &[])?;
    children(elements, &["a:clrScheme", "a:fontScheme", "a:fmtScheme"])?;
    unique_properties(elements)?;
    let scheme = required(elements, "a:fontScheme")?;
    attrs(scheme, &["name"])?;
    children(scheme, &["a:majorFont", "a:minorFont"])?;
    unique_properties(scheme)?;
    let minor = required(scheme, "a:minorFont")?;
    attrs(minor, &[])?;
    children(minor, &["a:latin", "a:ea", "a:cs", "a:font"])?;
    for slot in ["a:ea", "a:cs"] {
        // Only the empty base non-Latin slots in the witness are qualified.
        let slot = required(minor, slot)?;
        attrs(slot, &["typeface"])?;
        content(slot, Children::Empty)?;
        if slot.get("typeface") != Some("") {
            return Err(format!("unsupported nonempty {} theme typeface", slot.name));
        }
    }
    let mut scripts = BTreeSet::new();
    for supplemental in minor.elements().filter(|node| node.name == "a:font") {
        attrs(supplemental, &["script", "typeface"])?;
        content(supplemental, Children::Empty)?;
        if !supplemental.get("script").is_some_and(|script| {
            script.len() == 4
                && script.bytes().all(|b| b.is_ascii_alphabetic())
                && !script.eq_ignore_ascii_case("Latn")
                && scripts.insert(script.to_ascii_lowercase())
        }) || supplemental.get("typeface").is_none_or(str::is_empty)
        {
            return Err("unsupported supplemental script in a:minorFont".into());
        }
    }
    let latin = required(minor, "a:latin")?;
    attrs(latin, &["typeface"])?;
    content(latin, Children::Empty)?;
    latin
        .get("typeface")
        .filter(|name| {
            !name.is_empty()
                && name.len() <= 128
                && name.trim() == *name
                && !name.starts_with('+')
                && !name.chars().any(char::is_control)
        })
        .ok_or_else(|| "a:minorFont/a:latin requires a literal nonempty typeface".into())
}

fn children(node: &Node, allowed: &[&str]) -> Result<(), String> {
    content(node, Children::Elements)?;
    for child in node.elements() {
        if !allowed.contains(&child.name.as_str()) {
            return Err(format!("unsupported {} in {}", child.name, node.name));
        }
    }
    Ok(())
}

fn required<'a>(node: &'a Node, child: &str) -> Result<&'a Node, String> {
    unique(node, child)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("missing {child} in {}", node.name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opc::{RelationshipType, Target};

    #[test]
    fn minor_latin_is_a_unique_namespaced_literal_not_a_supplemental_mapping() {
        let parse = |minor: &str| {
            Node::parse(
                format!(
                    "<t:theme xmlns:t='http://schemas.openxmlformats.org/drawingml/2006/main'>\
                <t:themeElements><t:fontScheme><t:minorFont>{minor}</t:minorFont>\
                </t:fontScheme></t:themeElements></t:theme>"
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let exact = "<t:latin typeface='Exact'/><t:ea typeface=''/><t:cs typeface=''/>";
        assert_eq!(minor_face(&parse(exact)).unwrap(), "Exact");
        for (minor, reason) in [
            (
                format!("{exact}<t:latin typeface='Second'/>"),
                "ambiguous a:latin",
            ),
            (
                format!("{exact}<t:font script='Latn' typeface='Other'/>"),
                "supplemental script",
            ),
            (format!("{exact}<t:extLst/>"), "unsupported a:extLst"),
            (exact.replace("<t:latin", "<latin"), "unsupported latin"),
            (
                exact.replace("Exact", " Exact "),
                "literal nonempty typeface",
            ),
        ] {
            let error = minor_face(&parse(&minor)).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn refuses_ambiguous_external_oversize_override_and_embedded_resources() {
        let mut doc =
            ImportedDocument::open(include_bytes!("../../../assets/default.docx")).unwrap();
        let change = |doc: &mut ImportedDocument, change: fn(&mut ImportedDocument)| {
            let package = doc.package.clone();
            change(doc);
            let error = MinorLatin::new(doc, &doc.main).face().unwrap_err();
            doc.package = package;
            error
        };
        let ambiguous = change(&mut doc, |doc| {
            doc.package
                .relation(&doc.main, "theme", "styles.xml")
                .unwrap();
        });
        assert!(
            ambiguous.contains("ambiguous theme relationship"),
            "{ambiguous}"
        );
        let external = change(&mut doc, |doc| {
            let rels_path = "word/_rels/document.xml.rels";
            let mut rels = doc.package.xml(rels_path).unwrap();
            let link = rels
                .elements_mut()
                .find(|node| node.get("Type").unwrap().ends_with("/theme"))
                .unwrap();
            link.set("TargetMode", "External");
            doc.package.put(rels_path, rels).unwrap();
        });
        assert!(external.contains("external relationship"), "{external}");
        let wrong_type = change(&mut doc, |doc| {
            doc.package
                .content_type("word/theme/theme1.xml", "application/xml")
                .unwrap();
        });
        assert!(
            wrong_type.contains("invalid theme content type"),
            "{wrong_type}"
        );
        let oversized = change(&mut doc, |doc| {
            doc.package.parts.insert(
                "word/theme/theme1.xml".into(),
                vec![b' '; 64 * 1024 + 1].into(),
            );
        });
        assert!(oversized.contains("exceeds 64 KiB"), "{oversized}");
        let override_link = change(&mut doc, |doc| {
            doc.package.add_relationship(
                &doc.main,
                &RelationshipType::new("http://schemas.openxmlformats.org/officeDocument/2006/relationships/themeOverride").unwrap(),
                Target::External("https://example.invalid/theme.xml".into()),
            ).unwrap();
        });
        assert!(
            override_link.contains("unsupported theme override"),
            "{override_link}"
        );
        let embedded = change(&mut doc, |doc| {
            let path = "word/fontTable.xml";
            let mut fonts = doc.package.xml(path).unwrap();
            fonts
                .elements_mut()
                .next()
                .unwrap()
                .push(Node::new("w:embedRegular"));
            doc.package.put(path, fonts).unwrap();
        });
        assert!(
            embedded.contains("unsupported w:embedRegular"),
            "{embedded}"
        );
    }
}
