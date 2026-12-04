use rocx_layout::{Affinity, LayoutSession, TextPoint};

macro_rules! specimen {
    ($case:literal) => {
        include_bytes!(concat!(
            "fixtures/physical-numbering-restart-",
            $case,
            ".docx"
        ))
        .as_slice()
    };
}

#[test]
fn explicit_zero_preserves_the_counter_without_preserving_inactive_ancestors() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let control = session
        .open_sized_section_pages(include_bytes!("fixtures/physical-deep-decimal.docx"))
        .unwrap();
    let opened = session
        .open_sized_section_pages(specimen!("never"))
        .unwrap();
    let g = opened.geometry();
    assert_eq!(g.rows, control.geometry().rows);
    assert!(g.rows.len() > 3);
    let mut changed = Vec::new();
    for page in 0..g.rows.len() {
        let labels = g.page_list_labels(page).unwrap();
        let before = control.geometry().page_list_labels(page).unwrap();
        assert_eq!(labels.len(), before.len());
        for (label, default) in labels.iter().zip(before) {
            if label != default {
                changed.push((label.paragraph, label.text.as_str()));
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
                assert!(g.hit_test(page, label.x, caret.top).is_none());
            }
        }
    }
    assert_eq!(
        changed,
        [(14, "2.1.1.1.1.1.1.2.5."), (24, "3.1.1.1.1.1.1.1.6.")]
    );
    let error = session
        .open_sized_section_pages(specimen!("custom"))
        .err()
        .unwrap();
    assert!(error.contains("unsupported w:lvlRestart"), "{error}");
    let error = session
        .open_sized_section_pages(specimen!("missing-parent"))
        .err()
        .unwrap();
    assert!(
        error.contains("requires a preceding level 6 item"),
        "{error}"
    );
}
