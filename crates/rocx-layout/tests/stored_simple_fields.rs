use std::sync::Arc;

use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ORIGINAL: &[u8] = include_bytes!("fixtures/physical-stored-simple-field.docx");
const ALTERNATE: &[u8] = include_bytes!("fixtures/physical-stored-simple-field-alt.docx");
const TITLE: &[u8] = include_bytes!("fixtures/physical-stored-simple-field-title.docx");
const PAGE: &[u8] = include_bytes!("fixtures/physical-stored-simple-field-locked-page.docx");
const NUMPAGES: &[u8] =
    include_bytes!("fixtures/physical-stored-simple-field-locked-numpages.docx");
const UNLOCKED: &[u8] = include_bytes!("fixtures/physical-stored-simple-field-unlocked-page.docx");

#[test]
fn stored_result_wraps_as_text_but_does_not_offer_paragraph_edits() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let original = session.open_sized_section_pages(ORIGINAL).unwrap();
    let alternate = session.open_sized_section_pages(ALTERNATE).unwrap();
    let source = session.open_sized_section_pages(TITLE).unwrap();
    let geometry = source.geometry();
    let revised = alternate.geometry();
    assert_eq!(revised.layout.reuse.line_hits, 2);
    assert_eq!(revised.layout.reuse.page_hits, 2);
    assert!(Arc::ptr_eq(&geometry.rows[0], &revised.rows[0]));
    assert!(Arc::ptr_eq(&geometry.rows[0], &original.geometry().rows[0]));
    assert_eq!(geometry.layout.reuse.page_hits, 2);
    let point = |offset| TextPoint {
        paragraph: 0,
        offset,
    };
    let selection = geometry.selection_rects(point(4), point(15)).unwrap();
    assert_eq!(selection.len(), 2);
    let caret = geometry.caret_box(point(4), Affinity::Downstream).unwrap();
    assert_eq!(
        geometry.hit_test(caret.page, caret.x, caret.top),
        Some((0, 4))
    );
    assert!(
        source
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap_err()
            .contains("simple field paragraphs are read-only")
    );
    assert!(
        source
            .preview_replace(point(0), point(3), "New")
            .unwrap_err()
            .contains("simple field paragraphs are read-only")
    );
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = source
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(
        reopened
            .geometry()
            .selection_rects(point(4), point(15))
            .unwrap(),
        selection
    );
    assert!(session.open_sized_pages(ORIGINAL).is_err());
}

#[test]
fn locked_page_count_fields_keep_the_stored_text_in_a_paginated_document() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let baseline = session.open_sized_section_pages(ORIGINAL).unwrap();
    assert_eq!(
        session.open_sized_section_pages(UNLOCKED).err().unwrap(),
        "body block 0: inline 1: simple PAGE and NUMPAGES require an explicitly locked cache"
    );
    for data in [PAGE, NUMPAGES] {
        let opened = session.open_sized_section_pages(data).unwrap();
        let g = opened.geometry();
        assert_eq!(g.rows.len(), 2);
        assert_eq!(g.layout.paragraphs, baseline.geometry().layout.paragraphs);
        assert_eq!(g.layout.reuse.page_hits, 2);
        let point = |offset| TextPoint {
            paragraph: 0,
            offset,
        };
        let selection = g.selection_rects(point(4), point(15)).unwrap();
        assert_eq!(selection.len(), 2);
        assert_ne!(selection[0].row, selection[1].row);
        assert!(
            opened
                .preview_replace(point(4), point(15), "!")
                .unwrap_err()
                .contains("read-only")
        );
    }
}
