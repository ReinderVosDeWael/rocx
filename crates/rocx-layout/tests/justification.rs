use std::sync::Arc;

use rocx::editor::{BodyBlock, EditBatch, ImportedDocument, TextInsertion};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const LEFT: &[u8] = include_bytes!("fixtures/physical-justification-left.docx");
const JUSTIFIED: &[u8] = include_bytes!("fixtures/physical-justification.docx");

#[test]
fn justification_reflows_spaces_without_changing_breaks_or_source_offsets() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let left = session.open_sized_section_pages(LEFT).unwrap();
    let both = session.open_sized_section_pages(JUSTIFIED).unwrap();
    let cold = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(JUSTIFIED)
        .unwrap();
    let natural = left.geometry();
    let layout = both.geometry();
    assert_eq!(layout.rows, natural.rows);
    assert_eq!(layout.rows, cold.geometry().rows);
    assert_eq!(layout.layout.paragraphs, cold.geometry().layout.paragraphs);
    assert_eq!(layout.layout.reuse.shaped_hits, 2);
    assert_eq!(layout.layout.reuse.line_hits, 1);
    assert!(!Arc::ptr_eq(&natural.rows[0], &layout.rows[0]));
    assert!(Arc::ptr_eq(&natural.rows[5], &layout.rows[5]));
    let repeated = session.open_sized_section_pages(JUSTIFIED).unwrap();
    assert_eq!(repeated.geometry().layout.reuse.line_hits, 2);
    assert_eq!(
        repeated.geometry().layout.reuse.page_hits,
        layout.rows.len()
    );
    assert!(Arc::ptr_eq(
        &repeated.geometry().layout.paragraphs[0],
        &layout.layout.paragraphs[0]
    ));
    let restored = session.open_sized_section_pages(LEFT).unwrap();
    assert_eq!(
        restored.geometry().layout.paragraphs,
        natural.layout.paragraphs
    );
    assert_eq!(restored.geometry().layout.reuse.line_hits, 2);

    let before = &natural.layout.paragraphs[0];
    let after = &layout.layout.paragraphs[0];
    assert_eq!(before.len(), 5);
    for (a, b) in before.iter().zip(after.iter()) {
        assert_eq!((a.start, a.end), (b.start, b.end));
        assert_eq!(
            a.carets.iter().map(|c| c.offset).collect::<Vec<_>>(),
            b.carets.iter().map(|c| c.offset).collect::<Vec<_>>()
        );
    }
    assert_eq!(&before[3..], &after[3..]); // hard-ended and final spaced rows
    assert_eq!((before[0].width, after[0].width), (4629, 5440));
    let advance = |line: &rocx_layout::Line, offset| {
        let stops = &line.carets;
        let index = stops.iter().position(|c| c.offset == offset).unwrap();
        stops[index + 1].x - stops[index].x
    };
    assert_eq!(advance(&after[0], 3) - advance(&before[0], 3), 406);
    assert_eq!(advance(&after[0], 7) - advance(&before[0], 7), 405);
    assert_eq!(advance(&after[0], 11), advance(&before[0], 11));
    for (old, new) in before[0].glyphs.iter().zip(&after[0].glyphs) {
        let displacement = if old.cluster >= 8 {
            811
        } else if old.cluster >= 4 {
            406
        } else {
            0
        };
        assert_eq!(
            (new.id, new.cluster, new.y, new.x),
            (old.id, old.cluster, old.y, old.x + displacement)
        );
    }

    let point = |offset| TextPoint {
        paragraph: 0,
        offset,
    };
    let stop = |offset, affinity| layout.caret_box(point(offset), affinity).unwrap();
    let start = stop(3, Affinity::Downstream);
    let end = stop(4, Affinity::Downstream);
    assert_eq!(layout.hit_test(0, start.x + 1, start.top), Some((0, 3)));
    assert_eq!(layout.hit_test(0, end.x - 1, start.top), Some((0, 4)));
    let selection = layout.selection_rects(point(3), point(4)).unwrap();
    assert_eq!(selection.len(), 1);
    assert_eq!((selection[0].left, selection[0].right), (start.x, end.x));
    let upstream = stop(12, Affinity::Upstream);
    let downstream = stop(12, Affinity::Downstream);
    let spec = layout.page_metrics(0).unwrap().spec;
    assert_eq!((upstream.page, upstream.x), (0, spec.width - spec.right));
    assert_eq!((downstream.page, downstream.x), (1, spec.left));
}

#[test]
fn justification_keeps_neighbor_preview_bytes_and_reopens_warm_and_cold() {
    let make = || LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut session = make();
    assert!(
        session
            .open_pages(JUSTIFIED)
            .err()
            .unwrap()
            .contains("unsupported paragraph alignment")
    );
    assert!(
        session
            .open_sized_pages(JUSTIFIED)
            .err()
            .unwrap()
            .contains("w:jc=\"both\" requires sectioned body text")
    );
    let opened = session.open_sized_section_pages(JUSTIFIED).unwrap();
    let caret = opened
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let source = ImportedDocument::open(JUSTIFIED).unwrap();
    let BodyBlock::Paragraph(after) = &source.body()[1] else {
        panic!("expected successor paragraph");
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
    let warm = session.open_sized_section_pages(&edited).unwrap();
    let cold = make().open_sized_section_pages(&edited).unwrap();
    assert!(Arc::ptr_eq(
        &warm.geometry().layout.paragraphs[0],
        &opened.geometry().layout.paragraphs[0]
    ));
    assert_eq!(
        warm.geometry().layout.paragraphs,
        cold.geometry().layout.paragraphs
    );
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
}
