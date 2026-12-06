use rocx::editor_demo::*;
use std::io::{Cursor, Read, Write};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OFFICE_DOCUMENT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";

fn zip(entries: &[(&str, &[u8])], compression: CompressionMethod) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(compression);
    for (name, content) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(content).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn relationship(target: &str) -> String {
    format!(
        "<Relationships xmlns='{REL}'><Relationship Id='main' Type='{OFFICE_DOCUMENT}' Target='{target}'/></Relationships>"
    )
}

fn docx(body: &str) -> Vec<u8> {
    zip(
        &[
            ("_rels/.rels", relationship("word/document.xml").as_bytes()),
            (
                "word/document.xml",
                format!("<x:document xmlns:x='{W}'><x:body>{body}</x:body></x:document>")
                    .as_bytes(),
            ),
        ],
        CompressionMethod::Stored,
    )
}

#[test]
fn sample_and_new_document_are_deterministic_and_round_trip() {
    let model = sample();
    assert_eq!(model.title, "A Seed Library for Maple Branch");
    assert_eq!(model.paragraphs.len(), 4);
    let first = export_docx(&model).unwrap();
    assert_eq!(export_docx(&model).unwrap(), first);
    assert_eq!(open_docx(&first).unwrap(), model);
    assert!(preserving_leading_title(&first).unwrap());
    let mut xml = String::new();
    ZipArchive::new(Cursor::new(&first))
        .unwrap()
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let size = doc
        .descendants()
        .find(|n| n.has_tag_name((W, "pgSz")))
        .unwrap();
    assert_eq!(
        (size.attribute((W, "w")), size.attribute((W, "h"))),
        (Some("12240"), Some("15840"))
    );
    let margins = doc
        .descendants()
        .find(|n| n.has_tag_name((W, "pgMar")))
        .unwrap();
    assert_eq!(margins.attribute((W, "top")), Some("1296"));
    assert_eq!(margins.attribute((W, "left")), Some("1440"));

    let model = TextModel {
        title: String::new(),
        paragraphs: vec![
            "".into(),
            "  Café & <seeds> 🌱\tnotes\r\nNew line\r ".into(),
            "".into(),
        ],
    };
    let bytes = futures::executor::block_on(async { export_docx(&model) }).unwrap();
    assert!(preserving_leading_title(&bytes).unwrap());
    let reopened = open_docx(&bytes).unwrap();
    assert_eq!(reopened.title, "");
    assert_eq!(
        reopened.paragraphs,
        ["", "  Café & <seeds> 🌱\tnotes\nNew line\n ", ""]
    );
}

#[test]
fn alternate_main_part_flattens_wrapped_cells_in_source_order() {
    let source = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
        <x:document xmlns:x="{W}">
          <x:body>
            <x:del><x:p><x:r><x:t>Deleted paragraph</x:t></x:r></x:p></x:del>
            <x:sdt><x:sdtContent>
              <x:p><x:pPr><x:pStyle x:val="Title"/></x:pPr><x:r><x:t>Wrapped title 🌱</x:t></x:r></x:p>
            </x:sdtContent></x:sdt>
            <x:p><x:r><x:t>Before &amp;</x:t><x:tab/></x:r><x:ins><x:r><x:t>inserted</x:t></x:r></x:ins>
              <x:drawing><x:p><x:t>Not drawing text</x:t></x:p></x:drawing>
              <x:pict><x:p><x:t>Not picture text</x:t></x:p></x:pict><x:del><x:r><x:t>Not deleted text</x:t></x:r></x:del>
              <x:r><x:cr/><x:t>line</x:t><x:br/><x:t></x:t></x:r>
            </x:p>
            <x:tbl><x:tr><x:tc><x:p><x:t>Cell 1</x:t></x:p>
              <x:tbl><x:tr><x:tc><x:p><x:t>Nested</x:t></x:p></x:tc></x:tr></x:tbl>
              <x:p/>
            </x:tc><x:tc><x:p><x:t>Cell 2</x:t></x:p></x:tc></x:tr></x:tbl>
            <x:p><x:pPr><x:pStyle x:val="Title"/></x:pPr><x:t>Later Title</x:t></x:p>
          </x:body>
        </x:document>"#
    );
    let utf16: Vec<_> = [0xff, 0xfe]
        .into_iter()
        .chain(source.encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    let bytes = zip(
        &[
            (
                "_rels/.rels",
                relationship("/custom/./discard/../main.xml").as_bytes(),
            ),
            ("custom/main.xml", &utf16),
            ("word/header1.xml", b"Header content is never projected."),
        ],
        CompressionMethod::Deflated,
    );
    assert_eq!(
        open_docx(&bytes).unwrap(),
        TextModel {
            title: "Wrapped title 🌱".into(),
            paragraphs: [
                "Before &\tinserted\nline\n",
                "Cell 1",
                "Nested",
                "",
                "Cell 2",
                "Later Title"
            ]
            .map(String::from)
            .into(),
        }
    );
    assert!(preserving_leading_title(&bytes).is_err());
}

#[test]
fn preserving_title_uses_the_first_direct_body_block_only() {
    let title = "<x:p><x:pPr><x:pStyle x:val='Title'/></x:pPr></x:p>";
    let table = format!("<x:tbl><x:tr><x:tc>{title}</x:tc></x:tr></x:tbl>");
    assert!(!preserving_leading_title(&docx(&table)).unwrap());
    assert!(!preserving_leading_title(&docx(&format!("<x:p/>{title}"))).unwrap());
    assert!(preserving_leading_title(&docx(&format!("{title}<x:sectPr/>"))).unwrap());
}

#[test]
fn bounds_and_malformed_input_are_rejected() {
    assert!(open_docx(b"not a ZIP").is_err());
    assert!(open_docx(&vec![0; MAX_DOCX + 1]).is_err());
    let large = vec![b' '; MAX_DOCX];
    let oversized = zip(
        &[("a", &large), ("b", &large), ("c", b"x")],
        CompressionMethod::Deflated,
    );
    assert!(
        open_docx(&oversized)
            .unwrap_err()
            .to_string()
            .contains("ZIP exceeds limits")
    );
    let large_part = vec![b' '; MAX_DOCX + 1];
    assert!(
        open_docx(&zip(&[("a", &large_part)], CompressionMethod::Deflated))
            .unwrap_err()
            .to_string()
            .contains("ZIP exceeds limits")
    );

    let standard = relationship("word/document.xml");
    let main = format!("<w:document xmlns:w='{W}'><w:body/></w:document>");
    let dtd = format!("<!DOCTYPE w:document SYSTEM 'file:///not-read'>{main}");
    for bad_main in [
        dtd.as_bytes(),
        b"<malformed>",
        b"<document><body/></document>",
        b"\xff\xfe<",
    ] {
        let bytes = zip(
            &[
                ("_rels/.rels", standard.as_bytes()),
                ("word/document.xml", bad_main),
            ],
            CompressionMethod::Stored,
        );
        assert!(open_docx(&bytes).is_err());
        assert!(preserving_leading_title(&bytes).is_err());
    }

    let duplicate = zip(
        &[
            ("_rels/.rels", standard.as_bytes()),
            ("word/document.xml", main.as_bytes()),
            ("word/duplicat.xml", b"padding"),
        ],
        CompressionMethod::Stored,
    );
    assert_eq!("word/document.xml".len(), "word/duplicat.xml".len());
    let mut duplicate = duplicate;
    for offset in 0..duplicate.len() {
        if duplicate[offset..].starts_with(b"word/duplicat.xml") {
            duplicate[offset..offset + "word/document.xml".len()]
                .copy_from_slice(b"word/document.xml");
        }
    }
    assert!(
        open_docx(&duplicate)
            .unwrap_err()
            .to_string()
            .contains("ZIP exceeds limits")
    );
    assert!(preserving_leading_title(&duplicate).is_err());

    let extra = docx(&"<x:p/>".repeat(MAX_PARAGRAPHS + 1));
    assert!(
        open_docx(&extra)
            .unwrap_err()
            .to_string()
            .contains("2000 paragraphs")
    );
    let oversized_text = docx(&format!(
        "<x:p><x:t>{}</x:t></x:p>",
        "🌱".repeat(MAX_JSON / 4)
    ));
    assert!(
        open_docx(&oversized_text)
            .unwrap_err()
            .to_string()
            .contains("editor size limit")
    );
    let oversized_json = docx(&format!("<x:p>{}</x:p>", "<x:tab/>".repeat(MAX_JSON / 2)));
    assert!(
        open_docx(&oversized_json)
            .unwrap_err()
            .to_string()
            .contains("editor size limit")
    );
    let invalid = TextModel {
        title: "bad\0".into(),
        paragraphs: vec![],
    };
    assert!(export_docx(&invalid).is_err());
    assert!(
        serde_json::from_str::<TextModel>(r#"{"title":"","paragraphs":[],"extra":false}"#).is_err()
    );
}

#[test]
fn compare_payloads_not_container_bytes() {
    let a = zip(
        &[("main", b"value"), ("opaque", b"bytes")],
        CompressionMethod::Stored,
    );
    let b = zip(
        &[("opaque", b"bytes"), ("main", b"value")],
        CompressionMethod::Deflated,
    );
    let c = zip(
        &[("main", b"value"), ("opaque", b"other")],
        CompressionMethod::Stored,
    );
    assert_ne!(a, b);
    assert!(same_package_payloads(&a, &b).unwrap());
    assert!(!same_package_payloads(&a, &c).unwrap());
    assert!(same_package_payloads(&a, b"not a ZIP").is_err());
}

#[test]
fn only_internal_main_parts_are_imported_and_preserving_has_stricter_limits() {
    let main = format!("<w:document xmlns:w='{W}'><w:body/></w:document>");
    let internal = relationship("word/document.xml");
    let external = internal.replace(" Target=", " TargetMode='External' Target=");
    for rels in [
        external,
        internal.replace(
            "</Relationships>",
            &format!("<Relationship Id='other' Type='{OFFICE_DOCUMENT}' Target='word/document.xml'/></Relationships>"),
        ),
        relationship("../word/document.xml"),
    ] {
        let bytes = zip(
            &[("_rels/.rels", rels.as_bytes()), ("word/document.xml", main.as_bytes())],
            CompressionMethod::Stored,
        );
        assert!(open_docx(&bytes).is_err());
        assert!(preserving_leading_title(&bytes).is_err());
    }

    let names: Vec<_> = (0..MAX_PARTS).map(|i| format!("blank/{i}")).collect();
    let mut entries = vec![
        ("_rels/.rels", internal.as_bytes()),
        ("word/document.xml", main.as_bytes()),
    ];
    entries.extend(names.iter().map(|name| (name.as_str(), b"".as_slice())));
    let bytes = zip(&entries, CompressionMethod::Stored);
    assert!(open_docx(&bytes).is_ok());
    assert!(preserving_leading_title(&bytes).is_err());
}
