use rocx_layout::{Affinity, CaretMove, LayoutSession, TextPoint};

const INPUT: &[u8] = include_bytes!("fixtures/physical-fixed-grid-table.docx");
const SPAN: &[u8] = include_bytes!("fixtures/physical-horizontal-table-span.docx");
const REPEATED: &[u8] = include_bytes!("fixtures/physical-repeated-table-headers.docx");
const VERTICAL: &[u8] = include_bytes!("fixtures/physical-vertical-table-merge.docx");
const MINIMUM: &[u8] = include_bytes!("fixtures/physical-minimum-table-row-height.docx");
const EXACT: &[u8] = include_bytes!("fixtures/physical-exact-table-row-height.docx");
const CLIPPING: &[u8] = include_bytes!("fixtures/physical-exact-table-row-height-clip.docx");
const ALIGN_LEFT: &[u8] = include_bytes!("fixtures/physical-fixed-grid-align-left.docx");
const ALIGN_CENTER: &[u8] = include_bytes!("fixtures/physical-fixed-grid-align-center.docx");
const ALIGN_RIGHT: &[u8] = include_bytes!("fixtures/physical-fixed-grid-align-right.docx");
const ALIGN_HEIGHT: &[u8] = include_bytes!("fixtures/physical-fixed-grid-align-height.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn direct_table_alignment_translates_only_table_paint_on_all_sheets() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let left = session.open_sized_section_pages(ALIGN_LEFT).unwrap();
    let left = left.geometry();
    assert_eq!(
        left.rows.iter().map(|r| r.len()).collect::<Vec<_>>(),
        [1, 0, 1]
    );
    assert!(left.page_table_rows(0).unwrap().is_empty());
    for (bytes, dx) in [(ALIGN_CENTER, 321), (ALIGN_RIGHT, 643)] {
        let shifted = session.open_sized_section_pages(bytes).unwrap();
        let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
            .unwrap()
            .open_sized_section_pages(bytes)
            .unwrap();
        let snapshot = shifted.geometry();
        assert_eq!(snapshot.layout.reuse.page_hits, 1);
        assert_eq!(snapshot.layout.reuse.line_hits, 2);
        assert_eq!(snapshot.rows, left.rows);
        assert_eq!(snapshot.rows, cold.geometry().rows);
        for page in 0..3 {
            assert_eq!(
                snapshot.page_table_rows(page),
                cold.geometry().page_table_rows(page)
            );
            let mut expected = left.page_table_rows(page).unwrap().to_vec();
            for row in &mut expected {
                assert_eq!(row.x, 640);
                row.x += dx;
                for (column, cell) in row.cells.iter_mut().enumerate() {
                    assert_eq!((cell.x, cell.width), (640 + 2560 * column as i32, 2560));
                    cell.x += dx;
                    for line in &mut cell.rows {
                        assert_eq!(line.x, cell.x - dx + 128);
                        line.x += dx;
                        assert_eq!(snapshot.hit_test(page, line.x, line.top), None);
                    }
                }
            }
            assert_eq!(snapshot.page_table_rows(page).unwrap(), expected);
        }
        let caret = snapshot
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        assert_eq!(
            snapshot.hit_test(caret.page, caret.x, caret.top),
            Some((2, 2))
        );
        let edited = shifted
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        assert_eq!(
            edited,
            cold.preview_insert(caret.page, caret.x, caret.top, "!")
                .unwrap()
        );
        assert_eq!(
            session
                .open_sized_section_pages(ALIGN_HEIGHT)
                .err()
                .unwrap(),
            "body block 1: table row 1: explicit table alignment requires whole rectangular rows without headers or explicit heights"
        );
        let warm = session.open_sized_section_pages(bytes).unwrap();
        assert_eq!(warm.geometry().layout.reuse.page_hits, 3);
        for page in 0..3 {
            assert_eq!(
                warm.geometry().page_table_rows(page),
                snapshot.page_table_rows(page)
            );
        }
    }
}

#[test]
fn direct_minimum_height_moves_later_text_without_changing_earlier_pages() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let ordinary = session.open_sized_section_pages(INPUT).unwrap();
    let minimum = session.open_sized_section_pages(MINIMUM).unwrap();
    let snapshot = minimum.geometry();
    assert_eq!(ordinary.geometry().rows.len(), 3);
    assert_eq!(
        snapshot.rows.iter().map(|r| r.len()).collect::<Vec<_>>(),
        [1, 0, 0, 1]
    );
    assert_eq!(snapshot.layout.reuse.page_hits, 2);
    assert_eq!(snapshot.layout.reuse.line_hits, 2);
    let row = &snapshot.page_table_rows(2).unwrap()[0];
    assert_eq!(row.bottom - row.top, 2240);
    assert_eq!(row.cells[0].rows[0].top - row.top, 128);
    let point = TextPoint {
        paragraph: 2,
        offset: 2,
    };
    let after = snapshot.caret_box(point, Affinity::Downstream).unwrap();
    assert_eq!(after.page, 3);
    assert_eq!(
        snapshot.hit_test(after.page, after.x, after.top),
        Some((2, 2))
    );
}

#[test]
fn direct_exact_height_preserves_cell_placement_and_rejects_one_unit_of_clipping() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let ordinary = session.open_sized_section_pages(INPUT).unwrap();
    let exact = session.open_sized_section_pages(EXACT).unwrap();
    let snapshot = exact.geometry();
    assert_eq!(snapshot.layout.reuse.page_hits, 2);
    assert_eq!(
        snapshot.rows.iter().map(|r| r.len()).collect::<Vec<_>>(),
        [1, 0, 0, 1]
    );
    let [row] = snapshot.page_table_rows(2).unwrap() else {
        panic!("expected one exact row on its own sheet");
    };
    let ordinary_row = &ordinary.geometry().page_table_rows(2).unwrap()[0];
    assert_eq!((row.row, row.fragment_start, row.fragment_end), (1, 0, 1));
    assert_eq!((row.top, row.bottom), (640, 2880));
    assert_eq!(row.cells, ordinary_row.cells);
    assert_eq!(ordinary_row.bottom - ordinary_row.top, 1150);
    let ink = &row.cells[0].rows[0];
    assert_eq!((ink.top - row.top, ink.bottom - ink.top), (128, 894));
    assert_eq!(snapshot.hit_test(2, ink.x, ink.top), None);
    assert_eq!(
        session
            .open_sized_section_pages(CLIPPING)
            .err()
            .expect("359 twips rounds to 1149 units, one less than the cell needs"),
        concat!(
            "body block 1, table row 1, cell 0: exact row cell does not fit without clipping: ",
            "paragraph 0, line 0: row does not fit on a page"
        )
    );
    let retry = session.open_sized_section_pages(EXACT).unwrap();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_sized_section_pages(EXACT)
        .unwrap();
    assert_eq!(retry.geometry().layout.reuse.page_hits, 4);
    assert_eq!(retry.geometry().rows, cold.geometry().rows);
    for page in 0..snapshot.rows.len() {
        assert_eq!(
            retry.geometry().page_table_rows(page),
            cold.geometry().page_table_rows(page)
        );
    }
}

#[test]
fn vertical_continuation_is_kept_with_its_restart_and_has_no_paint() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let source = session.open_sized_section_pages(VERTICAL).unwrap();
    let geometry = source.geometry();
    assert_eq!(
        geometry.rows.iter().map(|r| r.len()).collect::<Vec<_>>(),
        [1, 0, 1]
    );
    assert!(geometry.page_table_rows(0).unwrap().is_empty());
    let table = geometry.page_table_rows(1).unwrap();
    assert_eq!(table.len(), 2);
    assert_eq!(table[0].bottom, table[1].top);
    assert_eq!(table[1].bottom - table[0].top, 2938);
    assert_eq!(table[0].cells[0].row_span, 2);
    assert_eq!(table[0].cells[0].rows.len(), 3);
    assert!(table[0].cells[0].rows.last().unwrap().bottom > table[0].bottom);
    assert_eq!(table[1].cells[0].row_span, 0);
    assert!(table[1].cells[0].rows.is_empty());
    let warm = session.open_sized_section_pages(VERTICAL).unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 3);
    assert_eq!(warm.geometry().page_table_rows(1).unwrap(), table);
}

#[test]
fn continued_table_materializes_header_paint_not_extra_source_rows() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let source = session.open_sized_section_pages(REPEATED).unwrap();
    let geometry = source.geometry();
    assert_eq!(
        geometry.rows.iter().map(|r| r.len()).collect::<Vec<_>>(),
        [1, 0, 0, 1]
    );
    let table = geometry.page_table_rows(2).unwrap();
    assert_eq!(
        table
            .iter()
            .map(|r| (r.row, r.repeated_header))
            .collect::<Vec<_>>(),
        [(0, true), (2, false)]
    );
    assert_eq!(table[0].top, 640);
    assert_eq!(table[0].bottom, table[1].top);
    let cell = &table[0].cells[0].rows[0];
    assert!(geometry.hit_test(2, cell.x, cell.top).is_none());
    let warm = session.open_sized_section_pages(REPEATED).unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 4);
    assert_eq!(warm.geometry().page_table_rows(2).unwrap(), table);
}

#[test]
fn horizontal_span_wraps_once_at_the_union_width() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let previous = session.open_sized_section_pages(INPUT).unwrap();
    let warm = session.open_sized_section_pages(SPAN).unwrap();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_sized_section_pages(SPAN)
        .unwrap();
    let snapshot = warm.geometry();
    assert_eq!(previous.geometry().rows.len(), 3);
    assert_eq!(snapshot.rows.len(), 2);
    assert_eq!(snapshot.rows, cold.geometry().rows);
    assert_eq!(snapshot.layout.reuse.line_hits, 2);
    for page in 0..snapshot.rows.len() {
        assert_eq!(
            snapshot.page_table_rows(page),
            cold.geometry().page_table_rows(page)
        );
    }
    let merged = &snapshot.page_table_rows(0).unwrap()[0];
    assert_eq!(merged.cells.len(), 1);
    assert_eq!(
        (merged.cells[0].width, merged.cells[0].lines.len()),
        (5120, 1)
    );
    assert_eq!(snapshot.page_table_rows(1).unwrap()[0].cells.len(), 2);
    let after = snapshot
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(after.page, 1);
    assert_eq!(
        snapshot.hit_test(after.page, after.x, after.top),
        Some((2, 2))
    );
}

#[test]
fn table_only_sheet_reserves_real_flow_space_without_text_stops() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(INPUT).is_err());
    let opened = session.open_sized_section_pages(INPUT).unwrap();
    let snapshot = opened.geometry();
    assert_eq!(
        snapshot.rows.iter().map(|r| r.len()).collect::<Vec<_>>(),
        [1, 0, 1]
    );
    assert!(snapshot.layout.paragraphs[1].is_empty());
    assert!(snapshot.page_table_rows(0).unwrap().is_empty());
    assert!(snapshot.page_table_rows(3).is_none());
    let first = &snapshot.page_table_rows(1).unwrap()[0];
    let second = &snapshot.page_table_rows(2).unwrap()[0];
    assert_eq!((first.body_index, first.row, second.row), (1, 0, 1));
    assert_eq!((first.x, first.top, first.bottom), (640, 640, 2684));
    assert_eq!(first.cells[0].width, 2560);
    assert_eq!(first.cells[0].rows.len(), 2);
    for (page, table) in [(1, first), (2, second)] {
        let ink = &table.cells[0].rows[0];
        assert_eq!(snapshot.hit_test(page, ink.x, ink.top), None);
    }
    let point = |paragraph, offset| TextPoint { paragraph, offset };
    let before = snapshot
        .visual_position(point(0, 6), Affinity::Upstream, None)
        .unwrap();
    let after = snapshot.move_caret(&before, CaretMove::Right).unwrap();
    assert_eq!(after.point, point(2, 0));
    assert_eq!(
        snapshot.move_caret(&after, CaretMove::Left).unwrap().point,
        before.point
    );
    assert!(
        snapshot
            .caret_box(point(1, 0), Affinity::Downstream)
            .is_none()
    );
    let rects = snapshot.selection_rects(point(0, 0), point(2, 5)).unwrap();
    assert_eq!(
        rects.iter().map(|rect| rect.page).collect::<Vec<_>>(),
        [0, 2]
    );

    let warm = session.open_sized_section_pages(INPUT).unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 3);
    let caret = snapshot
        .caret_box(point(2, 2), Affinity::Downstream)
        .unwrap();
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let warm_edit = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(warm_edit.geometry().layout.reuse.page_hits, 2);
    let cold_edit = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_sized_section_pages(&edited)
        .unwrap();
    assert_eq!(warm_edit.geometry().rows, cold_edit.geometry().rows);
    for page in 0..3 {
        assert_eq!(
            warm_edit.geometry().page_table_rows(page),
            cold_edit.geometry().page_table_rows(page)
        );
    }
}
