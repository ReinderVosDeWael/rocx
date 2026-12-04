use std::sync::Arc;

use rocx::editor::{BodyBlock, EditBatch, ImportedDocument, TextInsertion};
use rocx_layout::{Affinity, BookmarkLink, BookmarkRange, LayoutSession, TextPoint};

const SOURCE: &[u8] = include_bytes!("fixtures/physical-bookmark-link.docx");
const PLAIN: &[u8] = include_bytes!("fixtures/physical-bookmark-link-plain.docx");
const UNRESOLVED: &[u8] = include_bytes!("fixtures/physical-bookmark-link-unresolved.docx");
const CLUSTER: &[u8] = include_bytes!("fixtures/physical-bookmark-link-cluster.docx");
const POINT: &[u8] = include_bytes!("fixtures/physical-bookmark-link-point.docx");
const POINT_CLUSTER: &[u8] = include_bytes!("fixtures/physical-bookmark-link-point-cluster.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

fn point(paragraph: usize, offset: u32) -> TextPoint {
    TextPoint { paragraph, offset }
}

#[test]
fn bookmark_links_keep_source_endpoints_and_do_not_change_hits_or_placement() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(SOURCE).is_err());
    let plain = session.open_sized_section_pages(PLAIN).unwrap();
    let opened = session.open_sized_section_pages(SOURCE).unwrap();
    let plain = plain.geometry();
    let layout = opened.geometry();
    let target = BookmarkRange {
        name: "Destination".into(),
        paragraph: 1,
        end_paragraph: None,
        start: 2,
        end: 8,
    };
    assert!(plain.bookmark_links().is_empty());
    assert_eq!(layout.bookmarks(), std::slice::from_ref(&target));
    assert_eq!(
        layout.bookmark_links(),
        [(3, 14), (15, 18)].map(|(start, end)| BookmarkLink {
            paragraph: 0,
            start,
            end,
            target: target.clone(),
        })
    );
    assert_eq!(layout.layout.paragraphs, plain.layout.paragraphs);
    assert_eq!(layout.layout.reuse.page_hits, plain.rows.len());
    for (index, (a, b)) in layout.rows.iter().zip(&plain.rows).enumerate() {
        assert!(Arc::ptr_eq(a, b));
        assert!(layout.page_links(index).unwrap().is_empty());
    }
    for (paragraph, start, end) in [(0, 3, 14), (0, 15, 18), (1, 2, 8)] {
        let (start, end) = (point(paragraph, start), point(paragraph, end));
        let rects = layout.selection_rects(start, end).unwrap();
        assert_eq!(rects, plain.selection_rects(start, end).unwrap());
        if start == point(0, 3) {
            assert!(rects.first().unwrap().page < rects.last().unwrap().page);
        }
        let caret = layout.caret_box(start, Affinity::Downstream).unwrap();
        assert_eq!(
            layout.hit_test(caret.page, caret.x, caret.top),
            Some((paragraph, start.offset))
        );
        assert_eq!(
            plain.hit_test(caret.page, caret.x, caret.top),
            Some((paragraph, start.offset))
        );
        assert!(
            opened
                .preview_replace(start, end, "X")
                .unwrap_err()
                .contains("read-only")
        );
        assert!(
            opened
                .preview_insert(caret.page, caret.x, caret.top, "X")
                .unwrap_err()
                .contains("read-only")
        );
    }

    let edit = layout.caret_box(point(2, 2), Affinity::Downstream).unwrap();
    let bytes = opened
        .preview_insert(edit.page, edit.x, edit.top, "!")
        .unwrap();
    let direct = ImportedDocument::open(SOURCE).unwrap();
    let BodyBlock::Paragraph(after) = &direct.body()[2] else {
        panic!("expected the unrelated paragraph");
    };
    let expected = direct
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
    assert_eq!(bytes, expected);
    let restored = session.open_sized_section_pages(&bytes).unwrap();
    assert_eq!(
        restored.geometry().bookmark_links(),
        layout.bookmark_links()
    );
    assert_eq!(restored.geometry().bookmarks(), layout.bookmarks());
    assert_eq!(
        restored.geometry().layout.paragraphs[0..2],
        layout.layout.paragraphs[0..2]
    );
}

#[test]
fn bookmark_links_reject_unresolved_destinations_and_cluster_cuts() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    for (bytes, diagnostic) in [
        (UNRESOLVED, "no exact guarded body destination"),
        (
            CLUSTER,
            "bookmark hyperlink at scalar 3 is not a shaped caret boundary",
        ),
    ] {
        let error = session.open_sized_section_pages(bytes).err().unwrap();
        assert!(
            error.contains("body block 0") && error.contains(diagnostic),
            "{error}"
        );
    }
    assert_eq!(
        session
            .open_sized_section_pages(SOURCE)
            .unwrap()
            .geometry()
            .bookmark_links()
            .len(),
        2
    );
}

#[test]
fn collapsed_bookmark_retains_its_later_page_destination_without_selecting_text() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let range = session.open_sized_section_pages(SOURCE).unwrap();
    let opened = session.open_sized_section_pages(POINT).unwrap();
    let g = opened.geometry();
    let [target] = g.bookmarks() else {
        panic!("expected one point bookmark");
    };
    assert_eq!((target.paragraph, target.start, target.end), (1, 2, 2));
    assert_eq!(g.bookmark_links().len(), 2);
    assert!(g.bookmark_links().iter().all(|link| link.target == *target));
    assert_eq!(g.rows, range.geometry().rows);
    assert_eq!(g.layout.paragraphs, range.geometry().layout.paragraphs);
    assert_eq!(g.layout.reuse.page_hits, g.rows.len());
    let destination = point(target.paragraph, target.start);
    let caret = g.caret_box(destination, Affinity::Downstream).unwrap();
    assert!(caret.page > 0);
    assert_eq!(g.hit_test(caret.page, caret.x, caret.top), Some((1, 2)));
    assert!(
        g.selection_rects(destination, destination)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap_err(),
        "bookmark paragraphs are read-only in this layout profile"
    );
    let editable = g.caret_box(point(2, 2), Affinity::Downstream).unwrap();
    let preview = opened
        .preview_insert(editable.page, editable.x, editable.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&preview).unwrap();
    assert_eq!(reopened.geometry().bookmarks(), g.bookmarks());
    assert_eq!(reopened.geometry().bookmark_links(), g.bookmark_links());
    let error = session
        .open_sized_section_pages(POINT_CLUSTER)
        .err()
        .unwrap();
    assert!(
        error.contains("body block 1: bookmark at scalar 2 is not a shaped caret boundary"),
        "{error}"
    );
}
