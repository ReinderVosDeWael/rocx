use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const OMITTED: &[u8] = include_bytes!("fixtures/physical-default-row-split-implicit.docx");
const OMITTED_DIRECT: &[u8] =
    include_bytes!("fixtures/physical-default-row-split-implicit-direct.docx");
const EXPLICIT_FALSE: &[u8] =
    include_bytes!("fixtures/physical-default-row-split-split-direct.docx");
const EXPLICIT_TRUE: &[u8] =
    include_bytes!("fixtures/physical-default-row-split-keep-inherited.docx");
const MIXED: &[u8] = include_bytes!("fixtures/physical-default-row-split-mixed-implicit.docx");
const INERT_LOOK: &[u8] = include_bytes!("fixtures/physical-default-row-split-inert-look.docx");
const CONDITIONAL: &[u8] = include_bytes!("fixtures/physical-default-row-split-conditional.docx");

fn session() -> LayoutSession {
    LayoutSession::new(FONT.to_vec(), 768).unwrap()
}

fn same_geometry(actual: &PhysicalSnapshot, expected: &PhysicalSnapshot) {
    assert_eq!(actual.rows, expected.rows);
    assert_eq!(actual.layout.paragraphs, expected.layout.paragraphs);
    assert_eq!(actual.layout.pages, expected.layout.pages);
    for page in 0..actual.rows.len() {
        assert_eq!(actual.page_metrics(page), expected.page_metrics(page));
        assert_eq!(actual.page_table_rows(page), expected.page_table_rows(page));
    }
}

#[test]
fn omission_uses_actual_split_at_placement_and_reuses_only_equivalent_geometry() {
    let mut warm_session = session();
    let explicit = warm_session
        .open_sized_section_pages(EXPLICIT_FALSE)
        .unwrap();
    let geometry = explicit.geometry();
    assert_eq!(geometry.rows.len(), 2);
    for (page, begin, end, right_count) in [(0, 0, 3, 2), (1, 3, 4, 0)] {
        let [row] = geometry.page_table_rows(page).unwrap() else {
            panic!("expected one table fragment per sheet");
        };
        assert_eq!((row.body_index, row.row), (1, 0));
        assert_eq!((row.fragment_start, row.fragment_end), (begin, end));
        assert_eq!(row.cells[0].rows.len(), end - begin);
        assert_eq!(row.cells[1].rows.len(), right_count);
        for cell in &row.cells {
            assert_eq!(geometry.hit_test(page, cell.x, row.top), None);
            for line in &cell.rows {
                assert_eq!(geometry.hit_test(page, line.x, line.baseline), None);
            }
        }
    }
    let atomic = session().open_sized_section_pages(EXPLICIT_TRUE).unwrap();
    assert!(atomic.geometry().page_table_rows(0).unwrap().is_empty());
    let whole = &atomic.geometry().page_table_rows(1).unwrap()[0];
    assert_eq!((whole.fragment_start, whole.fragment_end), (0, 1));
    assert_eq!(whole.cells[0].rows.len(), 4);

    for (data, hits) in [(OMITTED_DIRECT, 2), (OMITTED, 1), (INERT_LOOK, 1)] {
        let warm = warm_session.open_sized_section_pages(data).unwrap();
        let cold = session().open_sized_section_pages(data).unwrap();
        assert_eq!(warm.geometry().layout.reuse.page_hits, hits);
        same_geometry(warm.geometry(), geometry);
        same_geometry(warm.geometry(), cold.geometry());
        let caret = warm
            .geometry()
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        assert_eq!(caret.page, 1);
        assert_eq!(
            warm.geometry().hit_test(caret.page, caret.x, caret.top),
            Some((2, 2))
        );
        let edit = |source: &rocx_layout::SectionedPages| {
            source
                .preview_insert(caret.page, caret.x, caret.top, "!")
                .unwrap()
        };
        let edited = edit(&warm);
        assert_eq!(edited, edit(&cold));
        let reopened = warm_session.open_sized_section_pages(&edited).unwrap();
        assert_eq!(reopened.geometry().layout.reuse.page_hits, 1);
        let fresh = session().open_sized_section_pages(&edited).unwrap();
        same_geometry(reopened.geometry(), fresh.geometry());
        for page in 0..2 {
            assert_eq!(
                reopened.geometry().page_table_rows(page),
                geometry.page_table_rows(page)
            );
        }
    }
}

#[test]
fn omitted_row_properties_still_reject_mixed_sizes_and_conditional_styles() {
    let mut warm = session();
    warm.open_sized_section_pages(OMITTED).unwrap();
    for (source, diagnostic) in [
        (
            MIXED,
            "body block 1, table row 0: omitted row properties require one effective cell text size",
        ),
        (
            CONDITIONAL,
            "styles: unsupported default table style property w:tblStylePr",
        ),
    ] {
        assert_eq!(
            warm.open_sized_section_pages(source).err().unwrap(),
            diagnostic
        );
        assert_eq!(
            session().open_sized_section_pages(source).err().unwrap(),
            diagnostic
        );
    }
}
