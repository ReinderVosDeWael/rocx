use std::sync::Arc;

use rocx::editor::{BodyBlock, EditBatch, ImportedDocument, TextInsertion};
use rocx_layout::{Affinity, BookmarkRange, LayoutSession, TextPoint};

const SOURCE: &[u8] = include_bytes!("fixtures/physical-direct-bookmark.docx");
const PLAIN: &[u8] = include_bytes!("fixtures/physical-direct-bookmark-plain.docx");
const UNMATCHED: &[u8] = include_bytes!("fixtures/physical-direct-bookmark-unmatched.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn bookmarks_preserve_geometry_scalar_hits_and_unrelated_edits() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(SOURCE).is_err());
    let plain = session.open_sized_section_pages(PLAIN).unwrap();
    let opened = session.open_sized_section_pages(SOURCE).unwrap();
    let snapshot = opened.geometry();
    assert!(plain.geometry().bookmarks().is_empty());
    assert_eq!(
        snapshot.bookmarks(),
        &[BookmarkRange {
            name: "Destination".into(),
            paragraph: 0,
            end_paragraph: None,
            start: 3,
            end: 14
        }]
    );
    assert_eq!(
        plain.geometry().layout.paragraphs,
        snapshot.layout.paragraphs
    );
    assert_eq!(snapshot.layout.reuse.page_hits, snapshot.rows.len());
    assert!(
        plain
            .geometry()
            .rows
            .iter()
            .zip(&snapshot.rows)
            .all(|(a, b)| Arc::ptr_eq(a, b))
    );

    let point = |paragraph, offset| TextPoint { paragraph, offset };
    let (start, end) = (point(0, 3), point(0, 14));
    let caret = snapshot.caret_box(start, Affinity::Downstream).unwrap();
    assert_eq!(
        snapshot.hit_test(caret.page, caret.x, caret.top),
        Some((0, 3))
    );
    let rects = snapshot.selection_rects(start, end).unwrap();
    assert!(rects.first().unwrap().page < rects.last().unwrap().page);
    assert_eq!(plain.geometry().selection_rects(start, end).unwrap(), rects);
    assert!(
        opened
            .preview_replace(start, end, "X")
            .unwrap_err()
            .contains("bookmark paragraphs are read-only")
    );
    assert!(
        opened
            .preview_insert(caret.page, caret.x, caret.top, "X")
            .unwrap_err()
            .contains("read-only")
    );

    assert!(
        session
            .open_sized_section_pages(UNMATCHED)
            .err()
            .unwrap()
            .contains("matching end")
    );
    let caret = snapshot
        .caret_box(point(1, 2), Affinity::Downstream)
        .unwrap();
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let source = ImportedDocument::open(SOURCE).unwrap();
    let BodyBlock::Paragraph(after) = &source.body()[1] else {
        panic!("expected paragraph")
    };
    let direct = source
        .preview_edits(EditBatch {
            text_insertions: &[TextInsertion {
                target: after.anchor.clone(),
                position: 2,
                text: "!".into(),
            }],
            ..Default::default()
        })
        .unwrap()
        .to_docx()
        .unwrap();
    assert_eq!(edited, direct);
    let restored = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(restored.geometry().bookmarks(), snapshot.bookmarks());
    assert_eq!(
        restored.geometry().layout.paragraphs[0],
        snapshot.layout.paragraphs[0]
    );
}
