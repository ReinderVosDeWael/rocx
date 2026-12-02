use std::sync::Arc;

use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const AUTHOR: &[u8] = include_bytes!("fixtures/physical-stored-metadata-field.docx");
const TITLE: &[u8] = include_bytes!("fixtures/physical-stored-metadata-field-alt.docx");
const PAGE: &[u8] = include_bytes!("fixtures/physical-stored-metadata-field-page.docx");
const LOCKED_PAGE: &[u8] = include_bytes!("fixtures/physical-locked-page-field.docx");
const LOCKED_NUMPAGES: &[u8] = include_bytes!("fixtures/physical-locked-page-field-alt.docx");

#[test]
fn metadata_and_locked_page_fields_render_only_the_saved_cache() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let author = session.open_sized_section_pages(AUTHOR).unwrap();
    let geometry = author.geometry();
    let Err(error) = session.open_sized_section_pages(PAGE) else {
        panic!("unlocked PAGE must not publish geometry");
    };
    assert!(error.contains("complex PAGE and NUMPAGES require an explicitly locked cache"));
    assert!(session.open_sized_pages(AUTHOR).is_err());

    let title = session.open_sized_section_pages(TITLE).unwrap();
    assert_eq!(title.geometry().layout.reuse.page_hits, 2);
    assert!(Arc::ptr_eq(&geometry.rows[0], &title.geometry().rows[0]));
    for locked in [LOCKED_PAGE, LOCKED_NUMPAGES] {
        assert!(session.open_sized_pages(locked).is_err());
        let opened = session.open_sized_section_pages(locked).unwrap();
        assert_eq!(opened.geometry().layout.reuse.page_hits, 2);
        assert!(Arc::ptr_eq(&geometry.rows[0], &opened.geometry().rows[0]));
    }
    let point = |offset| TextPoint {
        paragraph: 0,
        offset,
    };
    let selected = geometry.selection_rects(point(4), point(15)).unwrap();
    assert_eq!(selected.len(), 2);
    assert!(geometry.caret_box(point(19), Affinity::Upstream).is_some());
    assert!(geometry.caret_box(point(20), Affinity::Upstream).is_none());
    let caret = geometry.caret_box(point(4), Affinity::Downstream).unwrap();
    assert_eq!(
        geometry.hit_test(caret.page, caret.x, caret.top),
        Some((0, 4))
    );
    assert!(
        author
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap_err()
            .contains("complex field paragraphs are read-only")
    );
    assert!(
        author
            .preview_replace(point(0), point(3), "New")
            .unwrap_err()
            .contains("complex field paragraphs are read-only")
    );

    let neighbor = geometry
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = author
        .preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(
        reopened.geometry().selection_rects(point(4), point(15)),
        Some(selected)
    );
}
