use std::sync::Arc;

use rocx::editor::{BodyBlock, EditBatch, ImportedDocument, TextInsertion};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ORIGINAL: &[u8] = include_bytes!("fixtures/physical-inline-plain-text-control.docx");
const ALTERNATE: &[u8] = include_bytes!("fixtures/physical-inline-plain-text-control-alt.docx");
const DROPDOWN: &[u8] = include_bytes!("fixtures/physical-inline-dropdown-control.docx");
const DROPDOWN_ALT: &[u8] = include_bytes!("fixtures/physical-inline-dropdown-control-alt.docx");
const DROPDOWN_STALE: &[u8] =
    include_bytes!("fixtures/physical-inline-dropdown-control-stale.docx");
const MULTILINE: &[u8] = include_bytes!("fixtures/physical-inline-multiline-control.docx");
const MULTILINE_ALT: &[u8] = include_bytes!("fixtures/physical-inline-multiline-control-alt.docx");
const MULTILINE_PAGE_BREAK: &[u8] =
    include_bytes!("fixtures/physical-inline-multiline-control-page-break.docx");
const LOCKED: &[u8] = include_bytes!("fixtures/physical-inline-locked-text-control.docx");
const LOCKED_BOLD: &[u8] = include_bytes!("fixtures/physical-inline-locked-text-control-bold.docx");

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
fn direct_bold_cache_rejects_but_the_same_locked_plain_cache_is_read_only() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert_eq!(
        session
            .open_sized_section_pages(LOCKED_BOLD)
            .err()
            .as_deref(),
        Some("body block 0: inline 1: expected ordinary unformatted stored text")
    );
    let source = session.open_sized_section_pages(LOCKED).unwrap();
    let snapshot = source.geometry();
    let point = |paragraph, offset| TextPoint { paragraph, offset };
    // "See " occupies [0, 4), the cache occupies [4, 7), and " now" is [7, 11).
    for offset in [0, 4, 7, 11] {
        let caret = snapshot
            .caret_box(point(0, offset), Affinity::Downstream)
            .unwrap();
        assert_eq!(
            snapshot.hit_test(caret.page, caret.x, caret.top),
            Some((0, offset))
        );
        assert!(
            source
                .preview_insert(caret.page, caret.x, caret.top, "!")
                .unwrap_err()
                .contains("content control paragraphs are read-only")
        );
    }
    assert!(
        source
            .preview_replace(point(0, 4), point(0, 7), "!")
            .unwrap_err()
            .contains("content control paragraphs are read-only")
    );
    let after = snapshot
        .caret_box(point(1, 2), Affinity::Downstream)
        .unwrap();
    let edited = source
        .preview_insert(after.page, after.x, after.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(
        snapshot.layout.paragraphs[0],
        reopened.geometry().layout.paragraphs[0]
    );

    // Naming another regular face is not bold resolution, and the existing
    // named sectioned profile does not admit even an unformatted control.
    let mut named = LayoutSession::with_direct_fonts(
        "DejaVu Sans".into(),
        FONT.to_vec(),
        "Rocx Layout Fixture Sans".into(),
        include_bytes!("fonts/NotoSans-subset.ttf").to_vec(),
        768,
    )
    .unwrap();
    for bytes in [LOCKED, LOCKED_BOLD] {
        assert!(
            named
                .open_direct_font_section_pages(bytes)
                .err()
                .unwrap()
                .ends_with("unsupported w:sdt")
        );
    }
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

#[test]
fn multiline_control_break_occupies_one_scalar_and_metadata_does_not_reflow() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(MULTILINE).is_err());
    assert!(
        session
            .open_sized_section_pages(MULTILINE_PAGE_BREAK)
            .err()
            .unwrap()
            .contains("multiline control only supports unformatted text and ordinary line breaks")
    );
    let source = session.open_sized_section_pages(MULTILINE).unwrap();
    let snapshot = source.geometry();
    let point = |paragraph, offset| TextPoint { paragraph, offset };
    // The first row ends after the supplementary character. The second
    // begins after the one source w:br scalar, with no scalar for w:del.
    let caret = |offset| {
        snapshot
            .caret_box(point(0, offset), Affinity::Downstream)
            .unwrap()
    };
    for offset in [5, 6, 7, 16] {
        let c = caret(offset);
        assert_eq!(snapshot.hit_test(c.page, c.x, c.top), Some((0, offset)));
    }
    assert_ne!(caret(6).row, caret(7).row);
    assert!(
        snapshot
            .caret_box(point(0, 17), Affinity::Downstream)
            .is_none()
    );
    assert_eq!(
        snapshot
            .selection_rects(point(0, 4), point(0, 15))
            .unwrap()
            .len(),
        2
    );
    let c = caret(7);
    let error = "content control paragraphs are read-only";
    assert!(
        source
            .preview_insert(c.page, c.x, c.top, "!")
            .unwrap_err()
            .contains(error)
    );
    assert!(
        source
            .preview_replace(point(0, 5), point(0, 8), "!")
            .unwrap_err()
            .contains(error)
    );
    let alternate = session.open_sized_section_pages(MULTILINE_ALT).unwrap();
    assert_eq!(alternate.geometry().layout.reuse.page_hits, 2);
    assert!(Arc::ptr_eq(
        &snapshot.rows[0],
        &alternate.geometry().rows[0]
    ));

    let after = snapshot
        .caret_box(point(1, 2), Affinity::Downstream)
        .unwrap();
    let edited = source
        .preview_insert(after.page, after.x, after.top, "!")
        .unwrap();
    let direct = ImportedDocument::open(MULTILINE).unwrap();
    let BodyBlock::Paragraph(p) = &direct.body()[1] else {
        panic!("expected following paragraph")
    };
    let expected = direct
        .preview_edits(EditBatch {
            text_insertions: &[TextInsertion {
                target: p.anchor.clone(),
                position: 2,
                text: "!".into(),
            }],
            ..Default::default()
        })
        .unwrap()
        .to_docx()
        .unwrap();
    assert_eq!(edited, expected);
    assert_eq!(
        session
            .open_sized_section_pages(&edited)
            .unwrap()
            .geometry()
            .rows[0],
        snapshot.rows[0]
    );
}
