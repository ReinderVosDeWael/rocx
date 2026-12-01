use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ORIGINAL: &[u8] = include_bytes!("fixtures/physical-table-row-fragments.docx");
const UPDATED: &[u8] = include_bytes!("fixtures/physical-table-row-fragments-alt.docx");

fn check(snapshot: &PhysicalSnapshot) {
    assert_eq!(snapshot.rows.len(), 2);
    for (page, start, end, cell_lines, paragraph) in [(0, 0, 2, [2, 2], 0), (1, 2, 4, [2, 0], 2)] {
        let [fragment] = snapshot.page_table_rows(page).unwrap() else {
            panic!("expected one fragment on sheet {page}");
        };
        assert_eq!((fragment.body_index, fragment.row), (1, 0));
        assert_eq!(
            (fragment.fragment_start, fragment.fragment_end),
            (start, end)
        );
        assert_eq!(
            (fragment.cells[0].rows.len(), fragment.cells[1].rows.len()),
            (cell_lines[0], cell_lines[1])
        );
        assert!(!fragment.repeated_header);
        assert_eq!(snapshot.rows[page].len(), 1);
        assert_eq!(snapshot.rows[page][0].paragraph, paragraph);
        assert_eq!(snapshot.hit_test(page, fragment.x, fragment.top), None);
        for cell in &fragment.cells {
            assert_eq!(cell.rows.len(), cell.lines.len());
            for row in &cell.rows {
                assert!(row.line < cell.lines.len());
                assert!(row.top >= fragment.top && row.bottom <= fragment.bottom);
            }
        }
    }
    assert!(snapshot.page_table_rows(2).is_none());
    assert!(
        snapshot
            .caret_box(
                TextPoint {
                    paragraph: 1,
                    offset: 0
                },
                Affinity::Downstream
            )
            .is_none()
    );
}

#[test]
fn split_row_keeps_source_identity_and_warm_reflow_matches_cold() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let original = session.open_sized_section_pages(ORIGINAL).unwrap();
    check(original.geometry());
    let warm = session.open_sized_section_pages(UPDATED).unwrap();
    let cold = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(UPDATED)
        .unwrap();
    check(warm.geometry());
    assert_eq!(warm.geometry().layout.reuse.page_hits, 1);
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    for page in 0..2 {
        assert_eq!(
            warm.geometry().page_table_rows(page),
            cold.geometry().page_table_rows(page)
        );
    }
    assert_eq!(
        original.geometry().page_table_rows(0),
        warm.geometry().page_table_rows(0)
    );
    assert_ne!(
        original.geometry().page_table_rows(1),
        warm.geometry().page_table_rows(1)
    );
    let caret = original
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = original
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    check(reopened.geometry());
    for page in 0..2 {
        assert_eq!(
            original.geometry().page_table_rows(page),
            reopened.geometry().page_table_rows(page)
        );
    }
}
