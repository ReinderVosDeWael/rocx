use rocx_layout::{Affinity, LayoutSession, TextPoint};

macro_rules! specimen {
    ($case:literal) => {
        include_bytes!(concat!(
            "fixtures/physical-numbering-alignment-",
            $case,
            ".docx"
        ))
        .as_slice()
    };
}

#[test]
fn first_row_tab_is_fixed_while_the_label_aligns_relative_to_the_margin() {
    let font = include_bytes!("fonts/DejaVuSans-subset.ttf");
    let mut session = LayoutSession::new(font.to_vec(), 768).unwrap();
    let mut origins = Vec::new();
    for bytes in [specimen!("left"), specimen!("center"), specimen!("right")] {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        let caret = g
            .caret_box(
                TextPoint {
                    paragraph: 1,
                    offset: 0,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let label = g
            .page_list_labels(caret.page)
            .unwrap()
            .iter()
            .find(|label| label.paragraph == 1)
            .unwrap();
        assert_eq!(label.text, "11.");
        assert_eq!(caret.x, 72 * 64);
        assert!(g.hit_test(caret.page, label.x, caret.top).is_none());
        assert_eq!(g.hit_test(caret.page, caret.x, caret.top), Some((1, 0)));
        origins.push(label.x);
    }
    assert_eq!(origins[0], 36 * 64);
    assert!(origins[0] > origins[1] && origins[1] > origins[2]);
    assert_eq!(origins[0] - origins[1], (origins[0] - origins[2]) / 2);
    let error = session
        .open_sized_section_pages(specimen!("outside"))
        .err()
        .unwrap();
    assert!(
        error.contains("list label extends outside the page"),
        "{error}"
    );
}
