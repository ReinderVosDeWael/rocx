use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const COLUMNS: &[u8] = include_bytes!("fixtures/physical-equal-columns.docx");
const SEPARATOR: &[u8] = include_bytes!("fixtures/physical-equal-columns-separator.docx");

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
fn legacy_opening_and_separator_still_fail_closed() {
    let mut layout = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(layout.open_sized_pages(COLUMNS).is_err());
    assert_eq!(
        layout.open_sized_section_pages(SEPARATOR).err().as_deref(),
        Some("section 0: unsupported columnSeparator"),
    );
}
