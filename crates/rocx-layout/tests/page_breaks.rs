use rocx::editor::{BodyBlock, ImportedDocument, LayoutEdit, LayoutField, LayoutValue};
use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint, plain_section};

const DOCX: &[u8] = include_bytes!("fixtures/physical-page-breaks.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

fn assignments(snapshot: &PhysicalSnapshot) -> Vec<Vec<usize>> {
    snapshot
        .rows
        .iter()
        .map(|rows| rows.iter().map(|r| r.paragraph).collect())
        .collect()
}

#[test]
fn force_and_clear_paragraph_break_without_rewrapping() {
    let doc = ImportedDocument::open(DOCX).unwrap();
    assert!(
        plain_section(&doc).is_err(),
        "plain projection cannot carry the flag"
    );
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let initial = engine.open_pages(DOCX).unwrap();
    assert_eq!(assignments(initial.geometry()), [vec![0, 1], vec![2, 3]]);
    let BodyBlock::Paragraph(target) = &doc.body()[2] else {
        unreachable!()
    };
    let cleared = doc
        .preview_layout(&[LayoutEdit::Paragraph(
            target.anchor.clone(),
            LayoutField::PageBreakBefore,
            Some(LayoutValue::Boolean(false)),
        )])
        .unwrap()
        .to_docx()
        .unwrap();
    let warm = engine.open_pages(&cleared).unwrap();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_pages(&cleared)
        .unwrap();
    assert_eq!(assignments(warm.geometry()), [vec![0, 1, 2, 3]]);
    assert_eq!(warm.geometry().layout.reuse.line_hits, 4);
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    assert_eq!(
        warm.geometry().layout.paragraphs,
        cold.geometry().layout.paragraphs
    );
    assert_eq!(assignments(initial.geometry()), [vec![0, 1], vec![2, 3]]);
}

#[test]
fn working_edit_retains_direct_break_in_export() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut draft = engine.open_working_pages(DOCX, 2).unwrap();
    let start = draft
        .geometry()
        .visual_position(
            TextPoint {
                paragraph: 2,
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
    let BodyBlock::Paragraph(target) = &doc.body()[2] else {
        unreachable!()
    };
    assert_eq!(
        target.layout[&LayoutField::PageBreakBefore],
        LayoutValue::Boolean(true)
    );
    assert!(target.text.starts_with('X'));
}
