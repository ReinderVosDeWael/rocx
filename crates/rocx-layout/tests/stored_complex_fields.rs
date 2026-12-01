use std::sync::Arc;

use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ORIGINAL: &[u8] = include_bytes!("fixtures/physical-stored-complex-field.docx");
const ALTERNATE: &[u8] = include_bytes!("fixtures/physical-stored-complex-field-alt.docx");
const DIRTY: &[u8] = include_bytes!("fixtures/physical-stored-complex-field-dirty.docx");

#[test]
fn only_the_clean_cache_contributes_scalars_and_paint() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let source = session.open_sized_section_pages(ORIGINAL).unwrap();
    let geometry = source.geometry();
    let Err(diagnostic) = session.open_sized_section_pages(DIRTY) else {
        panic!("dirty field must not publish geometry");
    };
    assert!(diagnostic.contains("complex field requires a clean stored result"));
    let alternate = session.open_sized_section_pages(ALTERNATE).unwrap();
    assert_eq!(alternate.geometry().layout.reuse.page_hits, 2);
    assert!(Arc::ptr_eq(
        &geometry.rows[0],
        &alternate.geometry().rows[0]
    ));

    let simple = session
        .open_sized_section_pages(include_bytes!("fixtures/physical-stored-simple-field.docx"))
        .unwrap();
    assert!(Arc::ptr_eq(&geometry.rows[0], &simple.geometry().rows[0]));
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
        geometry
            .caret_box(point(20), Affinity::Downstream)
            .is_none()
    );
    assert!(
        source
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap_err()
            .contains("complex field paragraphs are read-only")
    );
    assert!(
        source
            .preview_replace(point(0), point(3), "New")
            .unwrap_err()
            .contains("complex field paragraphs are read-only")
    );

    let after = geometry
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = source
        .preview_insert(after.page, after.x, after.top, "!")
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
