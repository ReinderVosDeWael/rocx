use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint};

fn first(g: &PhysicalSnapshot, paragraph: usize) -> (&str, i32, i32) {
    let caret = g
        .caret_box(
            TextPoint {
                paragraph,
                offset: 0,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let label = g
        .page_list_labels(caret.page)
        .unwrap()
        .iter()
        .find(|label| label.paragraph == paragraph)
        .unwrap();
    assert!(g.hit_test(caret.page, label.x, caret.top).is_none());
    assert_eq!(
        g.hit_test(caret.page, caret.x, caret.top),
        Some((paragraph, 0))
    );
    (&label.text, label.x, caret.x)
}

#[test]
fn a_nested_replacement_can_change_default_gutter_alignment_and_suffix() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let base = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-nested-list-gutters-base.docx"
        ))
        .unwrap();
    let replacement = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-nested-list-gutters-replacement.docx"
        ))
        .unwrap();
    let a = base.geometry();
    let b = replacement.geometry();
    assert!(b.rows.len() > 3);
    let margin = 36 * 64;
    let (label, aligned, body) = first(a, 1);
    assert_eq!((label, body), ("1.", 72 * 64));
    let (label, replacement_x, replacement_body) = first(b, 1);
    assert_eq!((label, replacement_x), ("(4)", margin));
    assert!(aligned < margin && replacement_body > margin && replacement_body < body);
    let (_, right_x, tab) = first(b, 2);
    let (_, end_x, spaced) = first(b, 3);
    assert!(right_x < aligned);
    assert_eq!((right_x, tab), (end_x, 72 * 64));
    assert_eq!(spaced, margin + 244);
    assert_eq!(first(a, 10), first(b, 10));
    assert_eq!(first(b, 16).0, "3.");
    assert_eq!(first(b, 17).0, "(4)");
}
