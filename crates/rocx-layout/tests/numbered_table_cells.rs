use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn numbered_cells_keep_read_only_labels_and_separate_counter_streams() {
    let book = include_bytes!("fonts/DejaVuSans-subset.ttf");
    let mut session = LayoutSession::new(book.to_vec(), 768).unwrap();
    let opened = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-numbered-table-cells-separate.docx",
        ))
        .unwrap();
    let g = opened.geometry();
    let mut cells = Vec::new();
    let mut body = Vec::new();
    let mut row_pages = Vec::new();
    for page in 0..g.rows.len() {
        body.extend(
            g.page_list_labels(page)
                .unwrap()
                .iter()
                .map(|label| (label.paragraph, label.text.as_str())),
        );
        for row in g.page_table_rows(page).unwrap() {
            row_pages.push(page);
            for cell in &row.cells {
                let label = cell.label.as_ref().unwrap();
                let first = cell.rows.first().unwrap();
                assert_eq!(label.baseline, first.baseline);
                assert_eq!(first.x - label.x, 14 * 64);
                assert!(cell.rows.iter().all(|line| line.x == first.x));
                assert!(g.hit_test(page, label.x, first.top).is_none());
                assert!(g.hit_test(page, first.x, first.top).is_none());
                cells.push(label.text.as_str());
            }
        }
    }
    assert_eq!(cells, ["4.", "4.", "5.", "5."]);
    assert_eq!(body, [(0, "4."), (2, "5.")]);
    assert_eq!(row_pages.len(), 2);
    assert!(row_pages[0] < row_pages[1]);
    assert!(
        g.caret_box(
            TextPoint {
                paragraph: 1,
                offset: 0
            },
            Affinity::Downstream
        )
        .is_none()
    );
    let error = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-numbered-table-cells-shared.docx",
        ))
        .err()
        .unwrap();
    assert!(
        error.contains("numbered cells cannot share numId"),
        "{error}"
    );
}
