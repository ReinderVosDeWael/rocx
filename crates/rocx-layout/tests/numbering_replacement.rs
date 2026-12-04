use rocx_layout::{Affinity, LayoutSession, TextPoint};

macro_rules! specimen {
    ($mode:literal) => {
        include_bytes!(concat!(
            "fixtures/physical-numbering-level-replacement-",
            $mode,
            ".docx"
        ))
        .as_slice()
    };
}

#[test]
fn a_concrete_level_replacement_changes_only_its_own_generated_labels() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let control = session
        .open_sized_section_pages(specimen!("plain"))
        .unwrap();
    for (bytes, expected) in [
        (specimen!("replacement"), ["iv.", "v.", "1.", "vi.", "2."]),
        (specimen!("start"), ["vi.", "vii.", "1.", "viii.", "2."]),
    ] {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let geometry = opened.geometry();
        assert_eq!(geometry.rows, control.geometry().rows);
        assert!(geometry.rows.len() > 1);
        let cold = LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768)
            .unwrap()
            .open_sized_section_pages(bytes)
            .unwrap();
        assert_eq!(geometry.rows, cold.geometry().rows);
        let mut labels = Vec::new();
        for page in 0..geometry.rows.len() {
            let page_labels = geometry.page_list_labels(page);
            assert_eq!(page_labels, cold.geometry().page_list_labels(page));
            for label in page_labels.unwrap() {
                let stop = geometry
                    .caret_box(
                        TextPoint {
                            paragraph: label.paragraph,
                            offset: 0,
                        },
                        Affinity::Downstream,
                    )
                    .unwrap();
                assert_eq!(stop.page, page);
                assert!(geometry.hit_test(page, label.x, stop.top).is_none());
                labels.push(label.text.as_str());
            }
        }
        assert_eq!(labels, expected);
        let stop = geometry
            .caret_box(
                TextPoint {
                    paragraph: 3,
                    offset: 5,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let result = opened
            .preview_insert(stop.page, stop.x, stop.top, "!")
            .unwrap();
        let edited = session.open_sized_section_pages(&result).unwrap();
        for page in 0..geometry.rows.len() {
            assert_eq!(
                geometry.page_list_labels(page),
                edited.geometry().page_list_labels(page)
            );
        }
    }
    assert_eq!(
        session
            .open_sized_section_pages(specimen!("mismatched-level"))
            .err()
            .unwrap(),
        "mismatched replacement level"
    );
}
