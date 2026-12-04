use std::collections::BTreeMap;

use rocx_layout::{Affinity, LayoutSession, TextPoint};

macro_rules! specimen {
    ($name:literal) => {
        include_bytes!(concat!(
            "fixtures/physical-multilevel-overrides-",
            $name,
            ".docx"
        ))
        .as_slice()
    };
}

#[test]
fn overrides_are_independent_of_order_and_can_start_a_decimal_level_at_zero() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let first = session
        .open_sized_section_pages(specimen!("ordered"))
        .unwrap();
    let reordered = session
        .open_sized_section_pages(specimen!("reordered"))
        .unwrap();
    let g = first.geometry();
    assert_eq!(g.rows, reordered.geometry().rows);
    let mut generated = BTreeMap::new();
    for page in 0..g.rows.len() {
        assert_eq!(
            g.page_list_labels(page),
            reordered.geometry().page_list_labels(page)
        );
        for label in g.page_list_labels(page).unwrap() {
            generated.insert(label.paragraph, label.text.as_str());
            let caret = g
                .caret_box(
                    TextPoint {
                        paragraph: label.paragraph,
                        offset: 0,
                    },
                    Affinity::Downstream,
                )
                .unwrap();
            assert_eq!(caret.page, page);
            assert_eq!(g.hit_test(page, label.x, caret.top), None);
        }
    }
    for (paragraph, text) in [
        (0, "7."),
        (1, "iv."),
        (8, "7.iv.1.1.1.1.1.1.0."),
        (9, "2."),
        (10, "2.1."),
        (12, "7.iv.1.1.1.1.1.1.1."),
        (14, "7.iv.1.1.1.1.1.2.0."),
        (15, "2.2."),
        (24, "8.iv.1.1.1.1.1.1.0."),
    ] {
        assert_eq!(generated[&paragraph], text);
    }
    let error = session
        .open_sized_section_pages(specimen!("duplicate"))
        .err()
        .unwrap();
    assert!(error.contains("duplicate"), "{error}");
}
