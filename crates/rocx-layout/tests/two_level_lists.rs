use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ORIGINAL: &[u8] = include_bytes!("fixtures/physical-two-level-lists.docx");
const UPDATED: &[u8] = include_bytes!("fixtures/physical-two-level-lists-alt.docx");

fn check(snapshot: &PhysicalSnapshot, child: u32) {
    let labels: Vec<_> = (0..snapshot.rows.len())
        .flat_map(|page| snapshot.page_list_labels(page).unwrap())
        .collect();
    let expected = [
        (0, "2.".into()),
        (1, format!("2.{child}.")),
        (3, "2.".into()),
        (4, format!("2.{child}.")),
        (5, format!("2.{}.", child + 1)),
        (6, "3.".into()),
        (7, format!("3.{child}.")),
    ];
    assert_eq!(labels.len(), expected.len());
    for (label, (paragraph, text)) in labels.into_iter().zip(expected) {
        assert_eq!((label.paragraph, &label.text), (paragraph, &text));
        let caret = snapshot
            .caret_box(
                TextPoint {
                    paragraph,
                    offset: 0,
                },
                Affinity::Downstream,
            )
            .unwrap();
        assert!(label.x < caret.x);
        assert_eq!(snapshot.hit_test(caret.page, label.x, caret.top), None);
    }
}

#[test]
fn child_restart_and_numbering_only_revisions_keep_body_positions() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let original = session.open_sized_section_pages(ORIGINAL).unwrap();
    let updated = session.open_sized_section_pages(UPDATED).unwrap();
    let old = original.geometry();
    let warm = updated.geometry();
    check(old, 3);
    check(warm, 4);
    assert_eq!(warm.layout.reuse.page_hits, warm.rows.len());
    assert_eq!(old.rows, warm.rows);
    let cold = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(UPDATED)
        .unwrap();
    assert_eq!(cold.geometry().rows, warm.rows);
    for page in 0..warm.rows.len() {
        assert_eq!(
            warm.page_list_labels(page),
            cold.geometry().page_list_labels(page)
        );
    }
}
