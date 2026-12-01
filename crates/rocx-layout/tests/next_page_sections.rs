use std::sync::Arc;

use rocx::editor::{
    BodyBlock, EditBatch, ImportedDocument, LayoutEdit, LayoutField, LayoutValue, TextInsertion,
};
use rocx_layout::{Affinity, CaretMove, LayoutSession, PhysicalSnapshot, TextPoint};

const DOCX: &[u8] = include_bytes!("fixtures/physical-next-page-sections.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

fn engine(budget: usize) -> LayoutSession {
    LayoutSession::with_cache_budget(FONT.to_vec(), 768, budget).unwrap()
}

fn at(paragraph: usize, offset: u32) -> TextPoint {
    TextPoint { paragraph, offset }
}

fn origins(snapshot: &PhysicalSnapshot) -> Vec<Vec<(usize, usize, i32, i32)>> {
    snapshot
        .rows
        .iter()
        .map(|rows| {
            rows.iter()
                .map(|r| (r.paragraph, r.line, r.x, r.top))
                .collect()
        })
        .collect()
}

#[test]
fn explicit_next_page_sections_keep_global_carets_and_source_anchors() {
    let mut layout = engine(1 << 20);
    assert!(layout.open_sized_pages(DOCX).is_err());
    let opened = layout.open_sized_section_pages(DOCX).unwrap();
    let geometry = opened.geometry();
    assert_eq!(
        origins(geometry),
        [
            vec![(0, 0, 640, 640), (1, 0, 640, 1534), (1, 1, 640, 2428)],
            vec![(2, 0, 768, 896), (3, 0, 768, 1790)]
        ],
    );
    for (index, width, height) in [(0, 5120, 5760), (1, 7936, 7040)] {
        let metrics = geometry.page_metrics(index).unwrap();
        assert_eq!(
            (metrics.section, metrics.spec.width, metrics.spec.height),
            (index, width, height)
        );
    }
    assert!(geometry.page_metrics(2).is_none());
    let end = geometry
        .visual_position(at(1, 11), Affinity::Upstream, None)
        .unwrap();
    let begin = geometry.move_caret(&end, CaretMove::Right).unwrap();
    assert_eq!(begin.point, at(2, 0));
    let selection = geometry.selection_rects(at(1, 6), at(2, 5)).unwrap();
    assert_eq!(
        selection.iter().map(|rect| rect.page).collect::<Vec<_>>(),
        [0, 1]
    );

    let caret = geometry.caret_box(at(3, 3), Affinity::Downstream).unwrap();
    assert_eq!(
        geometry.hit_test(caret.page, caret.x, caret.top),
        Some((3, 3))
    );
    let bytes = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let source = ImportedDocument::open(DOCX).unwrap();
    let BodyBlock::Paragraph(target) = &source.body()[3] else {
        unreachable!()
    };
    let oracle = source
        .preview_edits(EditBatch {
            text_insertions: &[TextInsertion {
                target: target.anchor.clone(),
                position: 3,
                text: "!".into(),
            }],
            ..Default::default()
        })
        .unwrap()
        .to_docx()
        .unwrap();
    assert_eq!(bytes, oracle);
    let updated = layout.open_sized_section_pages(&bytes).unwrap();
    assert!(
        updated
            .geometry()
            .move_caret(&begin, CaretMove::Right)
            .is_none()
    );
    let edited = ImportedDocument::open(&bytes).unwrap();
    let BodyBlock::Paragraph(target) = &edited.body()[3] else {
        unreachable!()
    };
    assert_eq!(target.text, "Sec!ond");
}

#[test]
fn prior_section_can_gain_a_page_without_rewrapping_or_recomposing_the_next_section() {
    let mut layout = engine(1 << 20);
    let before = layout.open_sized_section_pages(DOCX).unwrap();
    let source = ImportedDocument::open(DOCX).unwrap();
    let sections = source.sections().unwrap();
    let smaller = source
        .preview_layout(&[LayoutEdit::Section(
            sections[0].anchor.clone(),
            LayoutField::PageHeight,
            Some(LayoutValue::Integer(1260)),
        )])
        .unwrap()
        .to_docx()
        .unwrap();
    let warm = layout.open_sized_section_pages(&smaller).unwrap();
    let cold = engine(0).open_sized_section_pages(&smaller).unwrap();
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    assert_eq!(
        warm.geometry().layout.paragraphs,
        cold.geometry().layout.paragraphs
    );
    assert_eq!(warm.geometry().layout.reuse.line_hits, 4);
    assert!(warm.geometry().layout.reuse.page_hits >= 1);
    assert_eq!(warm.geometry().rows.len(), 3);
    assert!(Arc::ptr_eq(
        &before.geometry().rows[1],
        &warm.geometry().rows[2]
    ));
    assert_eq!(
        warm.geometry().page_metrics(2),
        before.geometry().page_metrics(1)
    );
    assert_eq!(warm.geometry().page_metrics(0).unwrap().spec.height, 4032);

    let continuous = source
        .preview_layout(&[LayoutEdit::Section(
            sections[1].anchor.clone(),
            LayoutField::SectionType,
            Some(LayoutValue::Token("continuous".into())),
        )])
        .unwrap()
        .to_docx()
        .unwrap();
    let message = layout.open_sized_section_pages(&continuous).err().unwrap();
    assert!(
        message.contains("section 1: unsupported section type"),
        "{message}"
    );
    assert_eq!(
        layout
            .open_sized_section_pages(&smaller)
            .unwrap()
            .geometry()
            .rows,
        warm.geometry().rows
    );
}
