use rocx::{
    Alignment,
    editor::{BodyBlock, ImportedDocument, ParagraphAlignmentEdit},
};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const CONTROL: &[u8] = include_bytes!("fixtures/physical-line-numbering-control.docx");
const CONTINUOUS: &[u8] = include_bytes!("fixtures/physical-line-numbering-continuous-0.docx");

type Witness = (&'static [u8], [&'static [(usize, u32)]; 4]);

#[test]
fn restart_and_suppression_match_the_independent_witnesses_without_affecting_body() {
    let cases: &[Witness] = &[
        (
            include_bytes!("fixtures/physical-line-numbering-newPage-0.docx"),
            [
                &[(2, 2)],
                &[(5, 2), (7, 4)],
                &[(11, 2)],
                &[(14, 2), (16, 4)],
            ],
        ),
        (
            include_bytes!("fixtures/physical-line-numbering-newPage-17.docx"),
            [
                &[(2, 2)],
                &[(5, 2), (7, 4)],
                &[(9, 18), (12, 20)],
                &[(14, 2), (16, 4)],
            ],
        ),
        (
            include_bytes!("fixtures/physical-line-numbering-newSection-0.docx"),
            [
                &[(2, 2)],
                &[(4, 4), (6, 6)],
                &[(11, 2)],
                &[(13, 4), (15, 6)],
            ],
        ),
        (
            include_bytes!("fixtures/physical-line-numbering-newSection-17.docx"),
            [
                &[(2, 2)],
                &[(4, 4), (6, 6)],
                &[(9, 18), (12, 20)],
                &[(14, 22), (16, 24)],
            ],
        ),
        (
            CONTINUOUS,
            [
                &[(2, 2)],
                &[(4, 4), (6, 6)],
                &[(9, 8), (12, 10)],
                &[(14, 12), (16, 14)],
            ],
        ),
        (
            include_bytes!("fixtures/physical-line-numbering-continuous-17.docx"),
            [
                &[(2, 2)],
                &[(4, 4), (6, 6)],
                &[(9, 18), (12, 20)],
                &[(14, 22), (16, 24)],
            ],
        ),
    ];
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let plain = session.open_sized_section_pages(CONTROL).unwrap();
    let plain = plain.geometry();
    for &(bytes, expected) in cases {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let snapshot = opened.geometry();
        assert_eq!(snapshot.rows, plain.rows);
        assert_eq!(snapshot.layout.paragraphs, plain.layout.paragraphs);
        assert_eq!(snapshot.layout.reuse.page_hits, 4);
        for (page, expected) in expected.iter().enumerate() {
            assert_eq!(snapshot.page_metrics(page), plain.page_metrics(page));
            let labels = snapshot.page_line_numbers(page).unwrap();
            assert_eq!(plain.page_line_numbers(page), Some([].as_slice()));
            assert_eq!(
                labels
                    .iter()
                    .map(|label| (label.paragraph, label.number))
                    .collect::<Vec<_>>(),
                *expected,
            );
            for label in labels {
                let row = snapshot.rows[page]
                    .iter()
                    .find(|r| r.paragraph == label.paragraph)
                    .unwrap();
                assert_eq!(label.baseline, row.baseline);
                assert_eq!(label.text, label.number.to_string());
                assert_eq!(
                    label.x + label.advance,
                    snapshot.page_metrics(page).unwrap().spec.left - 768
                );
                assert!(!label.glyphs.is_empty());
                assert_eq!(snapshot.hit_test(page, label.x, row.baseline), None);
                assert_eq!(plain.hit_test(page, label.x, row.baseline), None);
            }
            for row in snapshot.rows[page].iter() {
                assert_eq!(
                    snapshot.hit_test(page, row.x, row.top),
                    Some((row.paragraph, 0))
                );
                assert_eq!(
                    snapshot.hit_test(page, row.x, row.top),
                    plain.hit_test(page, row.x, row.top)
                );
            }
        }
        assert_eq!(snapshot.page_line_numbers(4), None);
    }
}

#[test]
fn edited_numbering_recomposes_identically_warm_and_cold_and_rejects_unsupported_edits() {
    let new = || LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut session = new();
    let opened = session.open_sized_section_pages(CONTINUOUS).unwrap();
    let start = TextPoint {
        paragraph: 2,
        offset: 0,
    };
    let end = TextPoint {
        paragraph: 2,
        offset: 2,
    };
    let caret = opened
        .geometry()
        .caret_box(end, Affinity::Downstream)
        .unwrap();
    let edit = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let warm = session.open_sized_section_pages(&edit).unwrap();
    let cold = new().open_sized_section_pages(&edit).unwrap();
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    for page in 0..4 {
        assert_eq!(
            warm.geometry().page_line_numbers(page),
            cold.geometry().page_line_numbers(page)
        );
        assert_eq!(
            warm.geometry().page_line_numbers(page),
            opened.geometry().page_line_numbers(page)
        );
    }
    assert!(warm.geometry().layout.reuse.page_hits >= 3);

    for (text, message) in [
        ("", "authored empty paragraphs"),
        (&"A3 ".repeat(80), "soft wrapping"),
    ] {
        let edit = opened.preview_replace(start, end, text).unwrap();
        let error = session.open_sized_section_pages(&edit).err().unwrap();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn justification_rejects_numbered_flow_even_on_a_suppressed_row() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(CONTINUOUS).unwrap();
    let source = ImportedDocument::open(CONTINUOUS).unwrap();
    // Both rows already fit on one line. Index 1 suppresses its line label.
    for index in [0, 1] {
        let BodyBlock::Paragraph(paragraph) = &source.body()[index] else {
            panic!("expected a body paragraph");
        };
        let edited = source
            .preview(&[ParagraphAlignmentEdit {
                target: paragraph.anchor.clone(),
                alignment: Alignment::Justify,
            }])
            .unwrap()
            .to_docx()
            .unwrap();
        assert_eq!(
            session.open_sized_section_pages(&edited).err().unwrap(),
            format!("body block {index}: justification with line numbering is unsupported")
        );
    }
    let after = session.open_sized_section_pages(CONTINUOUS).unwrap();
    let (before, after) = (before.geometry(), after.geometry());
    assert_eq!(before.rows, after.rows);
    assert_eq!(after.layout.reuse.page_hits, before.rows.len());
    for page in 0..before.rows.len() {
        assert_eq!(
            before.page_line_numbers(page),
            after.page_line_numbers(page)
        );
    }
}
