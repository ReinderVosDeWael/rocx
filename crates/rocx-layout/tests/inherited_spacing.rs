use rocx::editor::{
    BodyBlock, EditBatch, ImportedDocument, LayoutEdit, LayoutField, LayoutValue, TextInsertion,
};
use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint};

const SOURCE: &[u8] = include_bytes!("fixtures/physical-inherited-spacing-inherited.docx");
const CONTROL: &[u8] = include_bytes!("fixtures/physical-inherited-spacing-control.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

fn new_session() -> LayoutSession {
    LayoutSession::new(FONT.to_vec(), 768).unwrap()
}

#[test]
fn document_and_based_on_spacing_reserve_rows_without_changing_scalar_hits() {
    let mut session = new_session();
    let control = session.open_sized_section_pages(CONTROL).unwrap();
    let inherited = session.open_sized_section_pages(SOURCE).unwrap();
    let a = control.geometry();
    let b = inherited.geometry();
    let caret = |g: &PhysicalSnapshot, paragraph, offset| {
        g.caret_box(TextPoint { paragraph, offset }, Affinity::Downstream)
            .unwrap()
    };
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    assert_eq!(b.layout.reuse.line_hits, 7);
    assert_eq!(b.layout.reuse.page_hits, 0);
    assert_eq!(a.rows[0].len(), 10);
    assert_eq!(b.rows[0].len(), 7);
    let natural = caret(a, 0, 3).top - caret(a, 0, 0).top;
    assert_eq!(natural, 894);
    let height = |line| (natural * line + 120) / 240;

    let normal_start = caret(b, 0, 0).top;
    let normal_second = caret(b, 0, 3).top;
    let leaf_start = caret(b, 1, 0).top;
    let leaf_second = caret(b, 1, 6).top;
    let reset_start = caret(b, 2, 0).top;
    let reset_second = caret(b, 2, 6).top;
    let detached_start = caret(b, 3, 0).top;
    assert_eq!(normal_start - caret(a, 0, 0).top, 320); // Normal before=100
    assert_eq!(normal_second - normal_start, height(276)); // doc defaults
    assert_eq!(leaf_start - normal_second, height(276) + 800); // max(200, 250)
    assert_eq!(leaf_second - leaf_start, height(300)); // leaf override
    assert_eq!(reset_start - leaf_second, height(300) + 704); // base after=220, direct before=0
    assert_eq!(reset_second - reset_start, natural); // direct line=240
    assert_eq!(detached_start - reset_second, natural); // direct after=0, detached before=0
    assert_eq!(caret(b, 3, 9).page, 1);
    assert_eq!(caret(b, 3, 9).top, caret(a, 0, 0).top); // not Normal's before
    assert_eq!(caret(b, 4, 0).top - caret(b, 3, 9).top, height(276) + 640);

    for (p, offset) in [
        (0, 1),
        (0, 2),
        (0, 3),
        (1, 6),
        (2, 6),
        (3, 9),
        (4, 6),
        (6, 2),
    ] {
        let plain = caret(a, p, offset);
        let spaced = caret(b, p, offset);
        assert_eq!(plain.x, spaced.x);
        assert_eq!(plain.bottom - plain.top, spaced.bottom - spaced.top);
        assert_eq!(
            a.hit_test(plain.page, plain.x, plain.top),
            Some((p, offset))
        );
        assert_eq!(
            b.hit_test(spaced.page, spaced.x, spaced.top),
            Some((p, offset))
        );
    }
    let first = caret(b, 0, 1);
    assert_eq!(b.hit_test(first.page, first.x, first.bottom + 1), None);

    let source = ImportedDocument::open(SOURCE).unwrap();
    let BodyBlock::Paragraph(nearby) = &source.body()[4] else {
        panic!("expected editable paragraph");
    };
    let nearby_caret = caret(b, 4, 6);
    let preview = inherited
        .preview_insert(nearby_caret.page, nearby_caret.x, nearby_caret.top, "!")
        .unwrap();
    let direct = source
        .preview_edits(EditBatch {
            text_insertions: &[TextInsertion {
                target: nearby.anchor.clone(),
                position: 6,
                text: "!".into(),
            }],
            ..Default::default()
        })
        .unwrap()
        .to_docx()
        .unwrap();
    assert_eq!(preview, direct);
    let reopened = session.open_sized_section_pages(&preview).unwrap();
    let cold = new_session().open_sized_section_pages(&preview).unwrap();
    assert_eq!(reopened.geometry().rows, cold.geometry().rows);
    assert_eq!(
        reopened.geometry().layout.paragraphs,
        cold.geometry().layout.paragraphs
    );
    assert_eq!(reopened.geometry().rows[0], b.rows[0]);
    assert_eq!(reopened.geometry().rows[2], b.rows[2]);
    assert!(reopened.geometry().layout.reuse.page_hits >= 2);
    let replay = session.open_sized_section_pages(&preview).unwrap();
    assert_eq!(replay.geometry().rows, cold.geometry().rows);
    assert_eq!(
        replay.geometry().layout.reuse.page_hits,
        cold.geometry().rows.len()
    );
}

#[test]
fn named_primary_geometry_matches_sized_spacing_with_document_defaults() {
    let mut named = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        FONT.to_vec(),
        "Layout Alternate".into(),
        include_bytes!("fonts/NotoSans-subset.ttf").to_vec(),
        768,
    )
    .unwrap();
    let mut sized = new_session();
    for input in [CONTROL, SOURCE] {
        let a = sized.open_sized_section_pages(input).unwrap();
        let b = named.open_direct_font_section_pages(input).unwrap();
        assert_eq!(a.geometry().rows, b.geometry().rows);
        assert_eq!(
            a.geometry().layout.paragraphs,
            b.geometry().layout.paragraphs
        );
    }
}

#[test]
fn inherited_spacing_does_not_compose_with_keep_or_justification() {
    let doc = ImportedDocument::open(SOURCE).unwrap();
    let BodyBlock::Paragraph(paragraph) = &doc.body()[0] else {
        panic!("expected paragraph");
    };
    for (field, value) in [
        (LayoutField::KeepTogether, LayoutValue::Boolean(true)),
        (LayoutField::Alignment, LayoutValue::Token("both".into())),
    ] {
        let edit = doc
            .preview_layout(&[LayoutEdit::Paragraph(
                paragraph.anchor.clone(),
                field,
                Some(value),
            )])
            .unwrap()
            .to_docx()
            .unwrap();
        assert_eq!(
            new_session()
                .open_sized_section_pages(&edit)
                .err()
                .as_deref(),
            Some(
                "body block 0: inherited spacing requires ordinary sized body text and line breaks"
            )
        );
    }
}
