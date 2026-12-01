use rocx::editor::{BodyBlock, ImportedDocument, LayoutEdit, LayoutField, LayoutValue};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const INPUT: &[u8] = include_bytes!("fixtures/physical-minimum-line-spacing.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn row_reservation_changes_breaks_but_retains_font_caret_bounds_and_wraps() {
    let source = ImportedDocument::open(INPUT).unwrap();
    let BodyBlock::Paragraph(paragraph) = &source.body()[1] else {
        unreachable!()
    };
    let edit = |field, value| LayoutEdit::Paragraph(paragraph.anchor.clone(), field, value);
    let base = source
        .preview_layout(&[
            edit(LayoutField::LineHeight, None),
            edit(LayoutField::LineRule, None),
        ])
        .unwrap()
        .to_docx()
        .unwrap();
    let keep = source
        .preview_layout(&[edit(
            LayoutField::KeepTogether,
            Some(LayoutValue::Boolean(true)),
        )])
        .unwrap()
        .to_docx()
        .unwrap();
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let base = session.open_sized_pages(&base).unwrap();
    let spaced = session.open_sized_pages(INPUT).unwrap();
    let a = base.geometry();
    let b = spaced.geometry();
    assert_eq!(a.rows.iter().map(|r| r.len()).collect::<Vec<_>>(), [3, 1]);
    assert_eq!(b.rows.iter().map(|r| r.len()).collect::<Vec<_>>(), [2, 2]);
    assert_eq!(b.layout.reuse.line_hits, 3);
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    let beta = b
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 6,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(beta.page, 1);
    assert_eq!(beta.bottom - beta.top, 894);
    assert_eq!(b.rows[1][1].top - beta.top, 1280);
    assert!(b.hit_test(1, beta.x, beta.bottom + 1).is_none());
    let warm = session.open_sized_pages(INPUT).unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 2);
    let keep = session.open_sized_pages(&keep).unwrap();
    assert_eq!(
        keep.geometry()
            .rows
            .iter()
            .map(|r| r.len())
            .collect::<Vec<_>>(),
        [1, 2, 1]
    );
}
