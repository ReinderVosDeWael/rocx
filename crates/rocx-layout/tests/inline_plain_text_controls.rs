use std::sync::Arc;

use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ORIGINAL: &[u8] = include_bytes!("fixtures/physical-inline-plain-text-control.docx");
const ALTERNATE: &[u8] = include_bytes!("fixtures/physical-inline-plain-text-control-alt.docx");
const DROPDOWN: &[u8] = include_bytes!("fixtures/physical-inline-dropdown-control.docx");
const DROPDOWN_ALT: &[u8] = include_bytes!("fixtures/physical-inline-dropdown-control-alt.docx");
const DROPDOWN_STALE: &[u8] =
    include_bytes!("fixtures/physical-inline-dropdown-control-stale.docx");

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

#[test]
fn stored_dropdown_selection_preserves_display_coordinates_and_edit_policy() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let source = session.open_sized_section_pages(DROPDOWN).unwrap();
    let a = source.geometry();
    let point = |paragraph, offset| TextPoint { paragraph, offset };
    assert_eq!(
        a.selection_rects(point(0, 4), point(0, 15)).unwrap().len(),
        2
    );
    let caret = a.caret_box(point(0, 4), Affinity::Downstream).unwrap();
    assert_eq!(a.hit_test(caret.page, caret.x, caret.top), Some((0, 4)));
    let error = "content control paragraphs are read-only";
    assert!(
        source
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap_err()
            .contains(error)
    );
    assert!(
        source
            .preview_replace(point(0, 15), point(0, 18), "next")
            .unwrap_err()
            .contains(error)
    );
    assert!(
        session
            .open_sized_section_pages(DROPDOWN_STALE)
            .err()
            .expect("reject a drop-down whose cache does not match the selection")
            .contains("drop-down cached text must match the stored selection display text")
    );
    let alternate = session.open_sized_section_pages(DROPDOWN_ALT).unwrap();
    let b = alternate.geometry();
    assert_eq!(b.layout.reuse.line_hits, 2);
    assert_eq!(b.layout.reuse.page_hits, 2);
    assert!(Arc::ptr_eq(&a.rows[0], &b.rows[0]));
    let plain = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(ORIGINAL)
        .unwrap();
    assert_eq!(a.rows, plain.geometry().rows);
    assert!(session.open_sized_pages(DROPDOWN).is_err());
    let next = a.caret_box(point(1, 2), Affinity::Downstream).unwrap();
    let edited = source
        .preview_insert(next.page, next.x, next.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(a.rows[0], reopened.geometry().rows[0]);
}
