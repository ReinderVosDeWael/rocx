use rocx::editor::{
    BodyBlock, EditBatch, ImportedDocument, LayoutEdit, LayoutField, LayoutValue, TextInsertion,
};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const SINGLE: &[u8] = include_bytes!("fixtures/physical-auto-line-spacing-single.docx");
const MULTIPLE: &[u8] = include_bytes!("fixtures/physical-auto-line-spacing-multiple.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn direct_multiplier_reflows_only_physical_rows_and_preserves_preview_source_mapping() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let plain = ImportedDocument::open(SINGLE).unwrap();
    let BodyBlock::Paragraph(spaced) = &plain.body()[1] else {
        panic!("expected paragraph")
    };
    let without_spacing = plain
        .preview_layout(&[
            LayoutEdit::Paragraph(spaced.anchor.clone(), LayoutField::LineHeight, None),
            LayoutEdit::Paragraph(spaced.anchor.clone(), LayoutField::LineRule, None),
        ])
        .unwrap()
        .to_docx()
        .unwrap();
    let plain = session.open_sized_pages(&without_spacing).unwrap();
    let single = session.open_sized_pages(SINGLE).unwrap();
    let multiple = session.open_sized_pages(MULTIPLE).unwrap();
    let a = single.geometry();
    let b = multiple.geometry();
    assert_eq!(a.rows, plain.geometry().rows);
    assert_eq!(a.layout.reuse.page_hits, 2);
    assert_eq!(a.rows.iter().map(|r| r.len()).collect::<Vec<_>>(), [3, 1]);
    assert_eq!(b.rows.iter().map(|r| r.len()).collect::<Vec<_>>(), [2, 2]);
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    assert_eq!(b.layout.reuse.line_hits, 3);
    assert_eq!(b.layout.reuse.page_hits, 0);
    let cold = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_pages(MULTIPLE)
        .unwrap();
    assert_eq!(b.rows, cold.geometry().rows);
    let warm = session.open_sized_pages(MULTIPLE).unwrap();
    assert_eq!(warm.geometry().rows, b.rows);
    assert_eq!(warm.geometry().layout.reuse.page_hits, 2);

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
    assert_eq!(b.rows[1][1].top - beta.top, 1118);
    assert_eq!(b.hit_test(beta.page, beta.x, beta.top), Some((1, 6)));
    assert_eq!(b.hit_test(beta.page, beta.x, beta.bottom + 1), None);

    let after = b
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let output = multiple
        .preview_insert(after.page, after.x, after.top, "!")
        .unwrap();
    let direct = ImportedDocument::open(MULTIPLE).unwrap();
    let BodyBlock::Paragraph(after) = &direct.body()[2] else {
        panic!("expected paragraph")
    };
    let direct = direct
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
    assert_eq!(output, direct);
    let reopened = session.open_sized_pages(&output).unwrap();
    assert_eq!(
        reopened.geometry().layout.paragraphs[1],
        b.layout.paragraphs[1]
    );
    assert_eq!(reopened.geometry().rows[0], b.rows[0]);
}

#[test]
fn invalid_multipliers_are_rejected_without_publishing_geometry() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let good = session.open_sized_pages(MULTIPLE).unwrap();
    assert_eq!(
        session.open_sized_section_pages(MULTIPLE).err().as_deref(),
        Some("body block 1: expected explicit positive atLeast line spacing")
    );
    let source = ImportedDocument::open(MULTIPLE).unwrap();
    let BodyBlock::Paragraph(spaced) = &source.body()[1] else {
        panic!("expected paragraph")
    };
    for (height, expected) in [
        (
            239,
            "body block 1: expected explicit auto line spacing of at least 240",
        ),
        (i32::MAX, "paragraph auto line height exceeds layout range"),
    ] {
        let edited = source
            .preview_layout(&[LayoutEdit::Paragraph(
                spaced.anchor.clone(),
                LayoutField::LineHeight,
                Some(LayoutValue::Integer(height)),
            )])
            .unwrap()
            .to_docx()
            .unwrap();
        assert_eq!(
            session.open_sized_pages(&edited).err().as_deref(),
            Some(expected)
        );
    }
    let retry = session.open_sized_pages(MULTIPLE).unwrap();
    assert_eq!(retry.geometry().rows, good.geometry().rows);
    assert_eq!(retry.geometry().layout.reuse.page_hits, 2);
}
