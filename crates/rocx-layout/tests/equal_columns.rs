use rocx::{
    Alignment,
    editor::{BodyBlock, ImportedDocument, ParagraphAlignmentEdit},
};
use rocx_layout::{Affinity, ColumnSeparator, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const COLUMNS: &[u8] = include_bytes!("fixtures/physical-equal-columns.docx");
const SEPARATOR: &[u8] = include_bytes!("fixtures/physical-equal-columns-separator.docx");

#[test]
fn justification_keeps_the_separate_two_column_guard() {
    let doc = ImportedDocument::open(COLUMNS).unwrap();
    let BodyBlock::Paragraph(paragraph) = &doc.body()[0] else {
        panic!("expected a body paragraph");
    };
    let edited = doc
        .preview(&[ParagraphAlignmentEdit {
            target: paragraph.anchor.clone(),
            alignment: Alignment::Justify,
        }])
        .unwrap()
        .to_docx()
        .unwrap();
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert_eq!(
        session.open_sized_section_pages(&edited).err().unwrap(),
        "body block 0: justification with two-column flow is unsupported"
    );
    assert!(session.open_sized_section_pages(COLUMNS).is_ok());
}

#[test]
fn guarded_columns_keep_source_order_carets_and_editable_geometry() {
    let new = || LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut layout = new();
    let opened = layout.open_sized_section_pages(COLUMNS).unwrap();
    let geometry = opened.geometry();
    assert_eq!(geometry.rows.len(), 2);
    let route = |geometry: &rocx_layout::PhysicalSnapshot, page: usize| {
        geometry.rows[page]
            .iter()
            .map(|row| (row.paragraph, row.x, row.top))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        route(geometry, 0),
        [
            (0, 640, 480),
            (1, 640, 1374),
            (2, 2752, 480),
            (3, 2752, 1374)
        ]
    );
    assert_eq!(route(geometry, 1), [(4, 640, 480)]);
    assert_eq!(geometry.hit_test(0, 2752, 480), Some((2, 0)));
    assert_eq!(geometry.hit_test(0, 2560, 480), None);
    assert_eq!(geometry.hit_test(1, 2752, 480), None);
    let start = TextPoint {
        paragraph: 1,
        offset: 0,
    };
    let end = TextPoint {
        paragraph: 2,
        offset: 1,
    };
    let rects = geometry.selection_rects(start, end).unwrap();
    assert_eq!(
        rects
            .iter()
            .map(|rect| (rect.page, rect.row))
            .collect::<Vec<_>>(),
        [(0, 1), (0, 2)]
    );
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 0,
                offset: 1,
            },
            Affinity::Upstream,
        )
        .unwrap();
    let export = opened
        .preview_insert(caret.page, caret.x, caret.top, " A A")
        .unwrap();
    let warm = layout.open_sized_section_pages(&export).unwrap();
    let cold = new().open_sized_section_pages(&export).unwrap();
    assert_eq!(route(warm.geometry(), 0)[2], (1, 2752, 480));
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    assert_eq!(warm.geometry().layout.pages, cold.geometry().layout.pages);
}

#[test]
fn column_separator_does_not_change_text_geometry_or_admit_gutter_hits() {
    let mut layout = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(layout.open_sized_pages(COLUMNS).is_err());
    assert!(layout.open_sized_pages(SEPARATOR).is_err());
    let plain = layout.open_sized_section_pages(COLUMNS).unwrap();
    let ruled = layout.open_sized_section_pages(SEPARATOR).unwrap();
    let with_rule = ruled.geometry();
    assert_eq!(plain.geometry().rows, with_rule.rows);
    assert_eq!(plain.geometry().layout.pages, with_rule.layout.pages);
    // A continued sheet fills the available body; the final one uses the
    // occupied height, even though only its left column is occupied.
    for (page, bottom) in [(0, 2560), (1, 1374)] {
        assert_eq!(plain.geometry().page_column_separator(page), None);
        assert_eq!(
            with_rule.page_column_separator(page),
            Some(ColumnSeparator {
                x: 2560,
                top: 480,
                bottom,
                thickness: 13,
            }),
        );
        assert_eq!(with_rule.hit_test(page, 2560, 700), None);
    }
    assert_eq!(with_rule.page_column_separator(2), None);
    let export = ruled.preview_insert(0, 1100, 480, " A A").unwrap();
    let warm = layout.open_sized_section_pages(&export).unwrap();
    let cold = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(&export)
        .unwrap();
    for page in 0..2 {
        assert_eq!(
            warm.geometry().page_column_separator(page),
            cold.geometry().page_column_separator(page)
        );
    }
    assert_eq!(
        warm.geometry().page_column_separator(1).unwrap().bottom,
        2268
    );
}
