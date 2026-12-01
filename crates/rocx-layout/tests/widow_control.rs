use rocx::editor::{BodyBlock, ImportedDocument, LayoutEdit, LayoutField, LayoutValue};
use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint};

const INPUT: &[u8] = include_bytes!("fixtures/physical-widow-control.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

fn rows(snapshot: &PhysicalSnapshot) -> Vec<usize> {
    snapshot.rows.iter().map(|page| page.len()).collect()
}

#[test]
fn direct_widow_control_changes_the_split_without_rewrapping() {
    let source = ImportedDocument::open(INPUT).unwrap();
    let BodyBlock::Paragraph(paragraph) = &source.body()[0] else {
        unreachable!()
    };
    let disabled = source
        .preview_layout(&[LayoutEdit::Paragraph(
            paragraph.anchor.clone(),
            LayoutField::WidowControl,
            Some(LayoutValue::Boolean(false)),
        )])
        .unwrap()
        .to_docx()
        .unwrap();
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(&disabled).unwrap();
    assert_eq!(rows(before.geometry()), [3, 1]);
    let after = session.open_sized_section_pages(INPUT).unwrap();
    assert_eq!(rows(after.geometry()), [2, 2]);
    assert_eq!(after.geometry().layout.reuse.line_hits, 1);
    assert_eq!(
        after.geometry().layout.paragraphs,
        before.geometry().layout.paragraphs
    );
    let row = &after.geometry().rows[1][0];
    let offset = after.geometry().layout.paragraphs[0][row.line].start;
    let caret = after
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 0,
                offset,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(caret.page, 1);
    assert_eq!(
        after.geometry().hit_test(caret.page, caret.x, caret.top),
        Some((0, offset))
    );
}
