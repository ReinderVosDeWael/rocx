use rocx_layout::{Affinity, CaretMove, LayoutSession, TextPoint};

const INPUT: &[u8] = include_bytes!("fixtures/physical-fixed-grid-table.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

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
