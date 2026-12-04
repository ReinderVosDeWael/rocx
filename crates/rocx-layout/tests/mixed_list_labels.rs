use rocx_layout::{Affinity, LayoutSession, TextPoint};

macro_rules! specimen {
    ($case:literal) => {
        include_bytes!(concat!(
            "fixtures/physical-mixed-list-labels-",
            $case,
            ".docx"
        ))
        .as_slice()
    };
}

#[test]
fn mixed_and_legal_templates_use_the_same_logical_counters_without_body_offsets() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let baseline = session
        .open_sized_section_pages(specimen!("mixed"))
        .unwrap();
    for (bytes, legal) in [
        (specimen!("legal"), true),
        (specimen!("explicit-false"), false),
    ] {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        assert!(g.rows.len() > 3);
        assert_eq!(g.rows, baseline.geometry().rows);
        let mut seen = 0;
        for page in 0..g.rows.len() {
            let labels = g.page_list_labels(page).unwrap();
            let expected = baseline.geometry().page_list_labels(page).unwrap();
            assert_eq!(labels.len(), expected.len());
            for (label, control) in labels.iter().zip(expected) {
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
                match label.paragraph {
                    1 | 10 | 17 => assert_eq!(label.text, "iv."),
                    2 => assert_eq!(label.text, if legal { "2.4.1." } else { "2.iv.1." }),
                    8 => assert_eq!(label.text, "2.iv.1.1.1.1.1.1.3."),
                    15 => assert_eq!(label.text, "v."),
                    18 => assert_eq!(label.text, if legal { "3.4.1." } else { "3.iv.1." }),
                    _ => assert_eq!(label, control),
                }
                seen += usize::from(label != control);
            }
        }
        assert_eq!(seen, if legal { 2 } else { 0 });
    }
    let bad = session
        .open_sized_section_pages(specimen!("forward-reference"))
        .err()
        .unwrap();
    assert!(bad.contains("label template"), "{bad}");
}
