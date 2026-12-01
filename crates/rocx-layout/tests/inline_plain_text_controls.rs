use std::sync::Arc;

use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ORIGINAL: &[u8] = include_bytes!("fixtures/physical-inline-plain-text-control.docx");
const ALTERNATE: &[u8] = include_bytes!("fixtures/physical-inline-plain-text-control-alt.docx");

#[test]
fn stored_control_text_is_read_only_and_ignores_tag_metadata_for_layout() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let source = session.open_sized_section_pages(ORIGINAL).unwrap();
    let alternate = session.open_sized_section_pages(ALTERNATE).unwrap();
    let a = source.geometry();
    let b = alternate.geometry();
    assert_eq!(b.layout.reuse.line_hits, 2);
    assert_eq!(b.layout.reuse.page_hits, 2);
    assert!(Arc::ptr_eq(&a.rows[0], &b.rows[0]));
    let point = |offset| TextPoint {
        paragraph: 0,
        offset,
    };
    assert_eq!(a.selection_rects(point(4), point(15)).unwrap().len(), 2);
    let caret = a.caret_box(point(4), Affinity::Downstream).unwrap();
    assert_eq!(a.hit_test(caret.page, caret.x, caret.top), Some((0, 4)));
    assert!(
        source
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap_err()
            .contains("content control paragraphs are read-only")
    );
    assert!(
        source
            .preview_replace(point(0), point(3), "New")
            .unwrap_err()
            .contains("content control paragraphs are read-only")
    );
    assert!(session.open_sized_pages(ORIGINAL).is_err());
}
