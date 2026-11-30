use std::sync::Arc;

use rocx::editor::{BodyBlock, ImportedDocument, LayoutEdit, LayoutField, LayoutValue};
use rocx_layout::{Affinity, LayoutSession, StoryKind, TextPoint};

const INPUT: &[u8] = include_bytes!("fixtures/physical-default-page-stories.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn inherited_story_uses_each_sections_width_without_changing_body_hits() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(engine.open_sized_pages(INPUT).is_err());
    let opened = engine.open_sized_section_pages(INPUT).unwrap();
    let geometry = opened.geometry();
    assert_eq!(geometry.rows.len(), 3);
    assert_eq!(
        geometry
            .rows
            .iter()
            .map(|rows| rows.len())
            .collect::<Vec<_>>(),
        [4, 3, 2],
    );
    let first = geometry.page_story(0, StoryKind::Header).unwrap();
    let second = geometry.page_story(1, StoryKind::Header).unwrap();
    let inherited = geometry.page_story(2, StoryKind::Header).unwrap();
    assert!(std::ptr::eq(first, second));
    assert_eq!(first.part_name.as_ref(), "word/header1.xml");
    assert_eq!(inherited.part_name, first.part_name);
    assert!(!first.inherited && inherited.inherited);
    assert_eq!((first.rows.len(), inherited.rows.len()), (2, 1));
    assert_eq!((first.rows[0].x, first.rows[0].top), (640, 512));
    assert_eq!((inherited.rows[0].x, inherited.rows[0].top), (768, 640));
    for page in 0..3 {
        let footer = geometry.page_story(page, StoryKind::Footer).unwrap();
        let header = geometry.page_story(page, StoryKind::Header).unwrap();
        let body = &geometry.rows[page];
        let spec = geometry.page_metrics(page).unwrap().spec;
        let footer_y = if page == 2 { 640 } else { 512 };
        assert_eq!(footer.part_name.as_ref(), "word/footer1.xml");
        assert_eq!(footer.inherited, page == 2);
        assert!(header.rows.last().unwrap().bottom <= body[0].top);
        assert!(footer.rows[0].top >= body.last().unwrap().bottom);
        assert_eq!(footer.rows[0].bottom, spec.height - footer_y);
        assert_eq!(
            geometry.hit_test(page, header.rows[0].x, header.rows[0].top),
            None
        );
        assert_eq!(
            geometry.hit_test(page, footer.rows[0].x, footer.rows[0].top),
            None
        );
    }
    assert!(geometry.page_story(3, StoryKind::Footer).is_none());
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 7,
                offset: 0,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let updated = engine.open_sized_section_pages(&edited).unwrap();
    let after = updated.geometry().page_story(2, StoryKind::Header).unwrap();
    assert_eq!(after.rows, inherited.rows);
    assert_eq!(after.layout.paragraphs, inherited.layout.paragraphs);
    let edited = ImportedDocument::open(&edited).unwrap();
    let BodyBlock::Paragraph(target) = &edited.body()[7] else {
        unreachable!()
    };
    assert_eq!(target.text, "!Row 8");
}

#[test]
fn invalid_story_band_keeps_last_successful_body_checkpoint() {
    let source = ImportedDocument::open(INPUT).unwrap();
    let sections = source.sections().unwrap();
    let too_small = source
        .preview_layout(&[LayoutEdit::Section(
            sections[0].anchor.clone(),
            LayoutField::MarginHeader,
            Some(LayoutValue::Integer(442)),
        )])
        .unwrap()
        .to_docx()
        .unwrap();
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = engine.open_sized_section_pages(INPUT).unwrap();
    let message = engine.open_sized_section_pages(&too_small).err().unwrap();
    assert!(
        message.contains("section 0 header word/header1.xml"),
        "{message}"
    );
    let warm = engine.open_sized_section_pages(INPUT).unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 3);
    for (before, after) in before.geometry().rows.iter().zip(&warm.geometry().rows) {
        assert!(Arc::ptr_eq(before, after));
    }
}
