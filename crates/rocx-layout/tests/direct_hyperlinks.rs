use std::sync::Arc;

use rocx::editor::{ImportedDocument, LayoutEdit, LayoutField, LayoutValue};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const SOURCE: &[u8] = include_bytes!("fixtures/physical-direct-hyperlink.docx");
const ALTERNATE: &[u8] = include_bytes!("fixtures/physical-direct-hyperlink-alternate.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn wrapped_hyperlink_retains_scalar_regions_and_reuses_target_independent_geometry() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(SOURCE).is_err());
    let first = session.open_sized_section_pages(SOURCE).unwrap();
    let alternate = session.open_sized_section_pages(ALTERNATE).unwrap();
    let a = first.geometry();
    let b = alternate.geometry();
    assert_eq!(a.rows.len(), 2);
    assert_eq!(b.layout.reuse.page_hits, 2);
    assert_eq!(b.layout.reuse.line_hits, 2);
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    assert!(Arc::ptr_eq(&a.rows[0], &b.rows[0]));
    let original = a.page_links(0).unwrap();
    let updated = b.page_links(0).unwrap();
    assert_eq!(original.len(), 2);
    assert_eq!(updated.len(), 2);
    for (a, b) in original.iter().zip(updated) {
        assert_eq!((a.paragraph, a.start, a.end), (0, 4, 15));
        assert_eq!(a.rect, b.rect);
        assert_eq!(a.target.as_ref(), "https://example.invalid/original");
        assert_eq!(b.target.as_ref(), "https://example.invalid/alternate");
    }
    assert!(a.page_links(1).unwrap().is_empty());
    assert!(a.page_links(2).is_none());
    let start = TextPoint {
        paragraph: 0,
        offset: 4,
    };
    let point = a.caret_box(start, Affinity::Downstream).unwrap();
    assert_eq!(a.hit_test(point.page, point.x, point.top), Some((0, 4)));
    assert!(
        first
            .preview_insert(point.page, point.x, point.top, "!")
            .unwrap_err()
            .contains("read-only")
    );
    assert!(
        first
            .preview_replace(
                start,
                TextPoint {
                    paragraph: 0,
                    offset: 6
                },
                "Other"
            )
            .unwrap_err()
            .contains("read-only")
    );
    let point = a
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = first
        .preview_insert(point.page, point.x, point.top, "!")
        .unwrap();
    let opened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(opened.geometry().page_links(0).unwrap(), original);
}

#[test]
fn one_link_can_paint_on_multiple_physical_sheets() {
    let source = ImportedDocument::open(SOURCE).unwrap();
    let sections = source.sections().unwrap();
    let smaller = source
        .preview_layout(&[LayoutEdit::Section(
            sections[0].anchor.clone(),
            LayoutField::PageHeight,
            Some(LayoutValue::Integer(1000)),
        )])
        .unwrap()
        .to_docx()
        .unwrap();
    let opened = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(&smaller)
        .unwrap();
    let snapshot = opened.geometry();
    for page in 0..2 {
        let [link] = snapshot.page_links(page).unwrap() else {
            panic!("expected one link portion")
        };
        assert_eq!(link.rect.page, page);
        assert_eq!((link.paragraph, link.start, link.end), (0, 4, 15));
    }
    assert!(snapshot.page_links(2).unwrap().is_empty());
}
