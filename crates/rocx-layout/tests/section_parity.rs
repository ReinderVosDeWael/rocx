use std::sync::Arc;

use rocx::editor::{ImportedDocument, LayoutEdit, LayoutField, LayoutValue};
use rocx_layout::{Affinity, CaretMove, LayoutSession, StoryKind, TextPoint};

const ODD: &[u8] = include_bytes!("fixtures/physical-odd-page-section.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn odd_start_inserts_a_blank_without_touching_authored_page_checkpoints() {
    let source = ImportedDocument::open(ODD).unwrap();
    let sections = source.sections().unwrap();
    let set_type = |section: usize, value: &str| {
        source
            .preview_layout(&[LayoutEdit::Section(
                sections[section].anchor.clone(),
                LayoutField::SectionType,
                Some(LayoutValue::Token(value.into())),
            )])
            .unwrap()
            .to_docx()
            .unwrap()
    };
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let even = session
        .open_sized_section_pages(&set_type(1, "evenPage"))
        .unwrap();
    assert_eq!(even.geometry().rows.len(), 4);
    let odd = session.open_sized_section_pages(ODD).unwrap();
    let geometry = odd.geometry();
    assert_eq!(geometry.rows.len(), 5);
    assert_eq!(geometry.layout.reuse.page_hits, 4);
    assert_eq!(geometry.is_parity_blank(3), Some(true));
    assert_eq!(geometry.is_parity_blank(4), Some(false));
    assert_eq!(geometry.is_parity_blank(5), None);
    assert_eq!(geometry.page_metrics(3), geometry.page_metrics(2));
    assert!(geometry.rows[3].is_empty());
    assert!(geometry.page_table_rows(3).unwrap().is_empty());
    assert!(geometry.page_glyph_colors(3).unwrap().is_empty());
    assert!(geometry.page_list_labels(3).unwrap().is_empty());
    assert_eq!(geometry.hit_test(3, 640, 3200), None);
    assert!(geometry.page_story(3, StoryKind::Header).is_none());
    assert!(geometry.page_story(3, StoryKind::Footer).is_none());
    assert_eq!(
        geometry.page_story(0, StoryKind::Header).unwrap().part_name,
        geometry.page_story(4, StoryKind::Header).unwrap().part_name
    );
    for (i, page) in [0, 1, 2, 4].into_iter().enumerate() {
        assert!(Arc::ptr_eq(&even.geometry().rows[i], &geometry.rows[page]));
    }
    let point = |paragraph, offset| TextPoint { paragraph, offset };
    let end = geometry
        .visual_position(point(6, 5), Affinity::Upstream, None)
        .unwrap();
    let next = geometry.move_caret(&end, CaretMove::Right).unwrap();
    assert_eq!(next.point, point(7, 0));
    let caret = geometry
        .caret_box(next.point, Affinity::Downstream)
        .unwrap();
    assert_eq!(caret.page, 4);
    let edited = odd
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    assert!(
        session
            .open_sized_section_pages(&edited)
            .unwrap()
            .geometry()
            .is_parity_blank(3)
            .unwrap()
    );
    let even_after_two_sheets = source
        .preview_layout(&[
            LayoutEdit::Section(
                sections[0].anchor.clone(),
                LayoutField::PageHeight,
                Some(LayoutValue::Integer(3080)),
            ),
            LayoutEdit::Section(
                sections[1].anchor.clone(),
                LayoutField::SectionType,
                Some(LayoutValue::Token("evenPage".into())),
            ),
        ])
        .unwrap()
        .to_docx()
        .unwrap();
    let even = session
        .open_sized_section_pages(&even_after_two_sheets)
        .unwrap();
    assert_eq!(even.geometry().rows.len(), 4);
    assert_eq!(even.geometry().is_parity_blank(2), Some(true));
    assert_eq!(even.geometry().page_metrics(3).unwrap().section, 1);
    assert!(
        session
            .open_sized_section_pages(&set_type(0, "oddPage"))
            .is_err()
    );
}
