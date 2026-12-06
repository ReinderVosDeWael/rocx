use rocx::editor::{BodyBlock, GuardedFormatEdit as Edit, ImportedDocument, ParagraphAnchor};
use std::io::{Cursor, Read, Write};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const STOCK: &[u8] = include_bytes!("../assets/default.docx");

fn payloads(bytes: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|i| {
            let mut member = archive.by_index(i).unwrap();
            let name = member.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            member.read_to_end(&mut bytes).unwrap();
            (name, bytes)
        })
        .collect()
}

fn witness(body: &str, styles: Option<&str>) -> Vec<u8> {
    let mut parts = payloads(STOCK);
    let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    parts.insert(
        "word/document.xml".into(),
        format!("<w:document xmlns:w='{w}'><w:body>{body}<w:sectPr/></w:body></w:document>")
            .into_bytes(),
    );
    if let Some(styles) = styles {
        parts.insert(
            "word/styles.xml".into(),
            format!("<w:styles xmlns:w='{w}'>{styles}</w:styles>").into_bytes(),
        );
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn anchor(doc: &ImportedDocument, slot: usize) -> &ParagraphAnchor {
    let BodyBlock::Paragraph(p) = &doc.body()[slot] else {
        panic!("expected paragraph")
    };
    &p.anchor
}

#[test]
fn whole_run_preserves_legacy_underline_but_a_split_rejects_it() {
    let bytes = witness(
        "<w:p><w:r><w:rPr><w:u w:val='thick'/></w:rPr><w:t>Plain 🌱 range</w:t></w:r></w:p>",
        None,
    );
    let doc = ImportedDocument::open(&bytes).unwrap();
    let guarded = doc.guarded_formatting().unwrap();
    let p = guarded.paragraph(anchor(&doc, 0)).unwrap().unwrap();
    assert_eq!(p.runs[0].underline_token.as_deref(), Some("thick"));
    assert!(p.runs[0].direct.underline.is_none());
    assert!(
        guarded
            .preview(anchor(&doc, 0), 6, 7, Edit::Bold(true))
            .is_err()
    );
    let edited = guarded
        .preview(anchor(&doc, 0), 0, 13, Edit::Bold(true))
        .unwrap()
        .unwrap();
    let old = payloads(&bytes);
    let new = payloads(&edited);
    for (name, data) in old {
        if name != "word/document.xml" {
            assert_eq!(new[&name], data);
        }
    }
    let doc = ImportedDocument::open(&edited).unwrap();
    let model = doc.guarded_formatting().unwrap();
    let p = model.paragraph(anchor(&doc, 0)).unwrap().unwrap();
    assert_eq!(p.runs[0].underline_token.as_deref(), Some("thick"));
    assert!(p.runs[0].bold);
    assert!(
        model
            .preview(anchor(&doc, 0), 6, 7, Edit::Bold(true))
            .unwrap()
            .is_none()
    );
    assert!(guarded.paragraph(anchor(&doc, 0)).is_err());
}

#[test]
fn strict_groups_and_body_ranges_do_not_leak_candidate_status() {
    let bytes = witness(
        concat!(
            "<w:p><w:r><w:t>Before</w:t></w:r></w:p>",
            "<w:p><w:pPr><w:mirrorIndents/></w:pPr><w:r><w:t>Opaque layout</w:t></w:r></w:p>",
            "<w:p><w:r><w:rPr><w:b/><w:b/></w:rPr><w:t>Duplicate toggle</w:t></w:r></w:p>",
            "<w:p><w:bookmarkStart w:id='+0007' w:name='range'/><w:r><w:t>Start</w:t></w:r></w:p>",
            "<w:p><w:r><w:t>Protected interior</w:t></w:r></w:p>",
            "<w:p><w:r><w:t>End</w:t></w:r><w:bookmarkEnd w:id='7'/></w:p>",
            "<w:p><w:r><w:t>After</w:t></w:r></w:p>",
        ),
        None,
    );
    let doc = ImportedDocument::open(&bytes).unwrap();
    let guard = doc.guarded_formatting().unwrap();
    let candidates: Vec<_> = (0..7)
        .map(|slot| guard.paragraph(anchor(&doc, slot)).unwrap().is_some())
        .collect();
    assert_eq!(candidates, [true, false, false, false, false, false, true]);
    for slot in 1..6 {
        assert!(
            guard
                .preview(anchor(&doc, slot), 0, 1, Edit::Bold(true))
                .is_err()
        );
    }
}

#[test]
fn applies_xor_across_defaults_and_styles_before_splitting_scalar_boundaries() {
    let styles = concat!(
        "<w:docDefaults><w:rPrDefault><w:rPr><w:b/><w:i/></w:rPr></w:rPrDefault></w:docDefaults>",
        "<w:style w:type='paragraph' w:styleId='Normal' w:default='1'><w:rPr><w:b/></w:rPr></w:style>",
        "<w:style w:type='paragraph' w:styleId='Heading1'><w:basedOn w:val='Normal'/><w:rPr><w:b w:val='0'/></w:rPr></w:style>",
        "<w:style w:type='character' w:styleId='Emphasis'><w:rPr><w:i/></w:rPr></w:style>",
    );
    let bytes = witness(
        concat!(
            "<w:p><w:pPr><w:pStyle w:val='Heading1'/></w:pPr>",
            "<w:r><w:rPr><w:rStyle w:val='Emphasis'/><w:rFonts w:ascii='Arial' w:hAnsi='Arial'/>",
            "<w:b w:val='0'/><w:color w:val='244649'/><w:vertAlign w:val='baseline'/></w:rPr>",
            "<w:t xml:space='preserve'> 🌱A </w:t></w:r><w:r><w:t>xyz</w:t></w:r></w:p>",
        ),
        Some(styles),
    );
    let doc = ImportedDocument::open(&bytes).unwrap();
    let model = doc.guarded_formatting().unwrap();
    let p = model.paragraph(anchor(&doc, 0)).unwrap().unwrap();
    assert_eq!(
        p.runs
            .iter()
            .map(|r| (r.bold, r.italic))
            .collect::<Vec<_>>(),
        [(false, false), (false, true)]
    );
    let output = model
        .preview(anchor(&doc, 0), 1, 5, Edit::Bold(true))
        .unwrap()
        .unwrap();
    let changed = ImportedDocument::open(&output).unwrap();
    let inspect = changed.guarded_formatting().unwrap();
    let r = &inspect
        .paragraph(anchor(&changed, 0))
        .unwrap()
        .unwrap()
        .runs;
    assert_eq!(
        r.iter()
            .map(|r| (r.text.as_str(), r.bold))
            .collect::<Vec<_>>(),
        [(" ", false), ("🌱A ", true), ("x", true), ("yz", false)]
    );
    let mut expected = r[0].direct.clone();
    expected.bold = Some(true);
    assert_eq!(r[1].direct, expected);
    assert!(
        model
            .preview(anchor(&doc, 0), 0, 8, Edit::Bold(true))
            .is_err()
    );
}
