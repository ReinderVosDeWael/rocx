use rocx_layout::{Affinity, LayoutSession, TextPoint};

macro_rules! specimen {
    ($mode:literal) => {
        include_bytes!(concat!("fixtures/physical-list-suffix-", $mode, ".docx")).as_slice()
    };
}

#[test]
fn default_tab_space_and_no_separator_place_the_same_label_without_synthetic_offsets() {
    let font = include_bytes!("fonts/DejaVuSans-subset.ttf");
    let mut session = LayoutSession::new(font.to_vec(), 768).unwrap();
    let mut starts = Vec::new();
    for bytes in [specimen!("tab"), specimen!("space"), specimen!("nothing")] {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        let point = TextPoint {
            paragraph: 1,
            offset: 0,
        };
        let caret = g.caret_box(point, Affinity::Downstream).unwrap();
        let label = g
            .page_list_labels(caret.page)
            .unwrap()
            .iter()
            .find(|label| label.paragraph == 1)
            .unwrap();
        assert_eq!((label.text.as_str(), label.x), ("11.", 10 * 64));
        assert!(g.hit_test(caret.page, label.x, caret.top).is_none());
        assert_eq!(g.hit_test(caret.page, caret.x, caret.top), Some((1, 0)));
        assert!(
            g.rows
                .iter()
                .flat_map(|rows| rows.iter())
                .filter(|row| row.line > 0)
                .all(|row| row.x == 10 * 64)
        );
        starts.push(caret.x);
        let edit = opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        let reopened = session.open_sized_section_pages(&edit).unwrap();
        assert_eq!(
            g.page_list_labels(caret.page),
            reopened.geometry().page_list_labels(caret.page)
        );
    }
    assert_eq!(starts[0], 46 * 64);
    assert_eq!(starts[1] - starts[2], 244);
    assert!(starts[0] > starts[1] && starts[2] > 10 * 64);
}
