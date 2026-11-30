use rocx::editor::{BodyBlock, ImportedDocument, LayoutEdit, LayoutField, LayoutValue};
use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint, plain_section};

const DOCX: &[u8] = include_bytes!("fixtures/physical-keep-lines.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

fn assignments(snapshot: &PhysicalSnapshot) -> Vec<Vec<usize>> {
    snapshot
        .rows
        .iter()
        .map(|rows| rows.iter().map(|r| r.paragraph).collect())
        .collect()
}

#[test]
fn keep_lines_changes_page_placement_not_wrapping() {
    let source = ImportedDocument::open(DOCX).unwrap();
    let BodyBlock::Paragraph(target) = &source.body()[1] else {
        unreachable!()
    };
    assert!(
        plain_section(&source).is_err(),
        "plain projection cannot carry keepLines"
    );
    let cleared = source
        .preview_layout(&[LayoutEdit::Paragraph(
            target.anchor.clone(),
            LayoutField::KeepTogether,
            Some(LayoutValue::Boolean(false)),
        )])
        .unwrap()
        .to_docx()
        .unwrap();
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let initial = engine.open_pages(DOCX).unwrap();
    assert_eq!(assignments(initial.geometry()), [vec![0, 0], vec![1, 1, 1]]);
    let split = engine.open_pages(&cleared).unwrap();
    assert_eq!(assignments(split.geometry()), [vec![0, 0, 1, 1], vec![1]]);
    assert_eq!(split.geometry().layout.reuse.line_hits, 2);
    let kept = engine.open_pages(DOCX).unwrap();
    assert_eq!(kept.geometry().layout.reuse.line_hits, 2);
    assert_eq!(initial.geometry().rows, kept.geometry().rows);
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_pages(&cleared)
        .unwrap();
    assert_eq!(split.geometry().rows, cold.geometry().rows);
    assert_eq!(
        split.geometry().layout.paragraphs,
        cold.geometry().layout.paragraphs
    );
}

#[test]
fn text_draft_exports_the_keep_lines_flag_and_matches_cold_geometry() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut draft = engine.open_working_pages(DOCX, 1).unwrap();
    let start = draft
        .geometry()
        .visual_position(
            TextPoint {
                paragraph: 1,
                offset: 0,
            },
            Affinity::Downstream,
            None,
        )
        .unwrap();
    draft
        .apply(&mut engine, &start, &start, "X")
        .unwrap()
        .unwrap();
    let export = draft.export_docx(draft.geometry()).unwrap();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_pages(&export)
        .unwrap();
    assert_eq!(draft.geometry().rows, cold.geometry().rows);
    let doc = ImportedDocument::open(&export).unwrap();
    let BodyBlock::Paragraph(target) = &doc.body()[1] else {
        unreachable!()
    };
    assert_eq!(
        target.layout[&LayoutField::KeepTogether],
        LayoutValue::Boolean(true)
    );
    assert!(target.text.starts_with('X'));
}
