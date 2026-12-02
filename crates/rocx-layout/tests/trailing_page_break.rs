use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const SPLIT: &[u8] = include_bytes!("fixtures/physical-trailing-page-break.docx");
const FLAT: &[u8] = include_bytes!("fixtures/physical-trailing-page-break-flat.docx");
const START: &[u8] = include_bytes!("fixtures/physical-trailing-page-break-start.docx");

#[test]
fn explicit_ltr_start_has_the_same_geometry_as_left_for_the_break_pair() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let left = session.open_sized_section_pages(SPLIT).unwrap();
    let start = session.open_sized_section_pages(START).unwrap();
    assert_eq!(left.geometry().rows, start.geometry().rows);
    assert_eq!(
        left.geometry().layout.paragraphs,
        start.geometry().layout.paragraphs
    );
    assert_eq!(start.geometry().layout.reuse.line_hits, 2);
    assert_eq!(start.geometry().layout.reuse.page_hits, 2);
}

#[test]
fn a_trailing_inline_page_break_moves_only_the_following_paragraph() {
    let source = rocx::editor::ImportedDocument::open(SPLIT).unwrap();
    let checked = rocx::editor::layout_bridge::resolve_sectioned_table_flow(&source, 768).unwrap();
    assert_eq!(checked.trailing_page_breaks, [(0, 1)]);
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let original = session.open_sized_section_pages(FLAT).unwrap();
    let split = session.open_sized_section_pages(SPLIT).unwrap();
    let flat = session.open_sized_section_pages(FLAT).unwrap();
    let cold = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(SPLIT)
        .unwrap();
    let geometry = split.geometry();
    assert_eq!(geometry.rows.len(), 2);
    assert_eq!(geometry.rows[0].len(), 1);
    assert_eq!(geometry.rows[1].len(), 1);
    assert_eq!(geometry.rows[1][0].paragraph, 1);
    assert_eq!(geometry.rows, cold.geometry().rows);
    assert_eq!(flat.geometry().rows.len(), 1);
    assert_eq!(original.geometry().rows, flat.geometry().rows);
    assert_eq!(
        geometry.layout.paragraphs,
        flat.geometry().layout.paragraphs
    );
    assert_eq!(geometry.layout.reuse.line_hits, 2);
    assert_eq!(flat.geometry().layout.reuse.line_hits, 2);

    let caret = |paragraph, offset| {
        geometry.caret_box(TextPoint { paragraph, offset }, Affinity::Downstream)
    };
    let end = caret(0, 6).unwrap();
    assert_eq!(end.page, 0);
    assert!(caret(0, 7).is_none());
    assert!(
        split
            .preview_insert(end.page, end.x, end.top, "!")
            .unwrap_err()
            .contains("read-only")
    );
    let start = caret(1, 0).unwrap();
    assert_eq!(start.page, 1);
    assert_eq!(
        geometry.hit_test(start.page, start.x, start.top),
        Some((1, 0))
    );
    let edited = split
        .preview_insert(start.page, start.x, start.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(reopened.geometry().rows.len(), 2);
    assert_eq!(reopened.geometry().layout.paragraphs[1][0].end, 6);
}

#[test]
fn the_legacy_named_face_opener_does_not_admit_inline_page_breaks() {
    let mut session = LayoutSession::with_direct_fonts(
        "Primary".into(),
        FONT.to_vec(),
        "Alternate".into(),
        include_bytes!("fonts/NotoSans-subset.ttf").to_vec(),
        768,
    )
    .unwrap();
    assert!(session.open_direct_font_pages(FLAT).is_ok());
    assert!(session.open_direct_font_pages(SPLIT).is_err());
}
