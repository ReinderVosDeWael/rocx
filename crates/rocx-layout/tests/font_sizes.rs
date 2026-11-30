use rocx::RunFormat;
use rocx::editor::{
    BodyBlock, EditBatch, ImportedDocument, ImportedInlineNode, InlineAction, InlineEdit,
};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const DOCX: &[u8] = include_bytes!("fixtures/physical-font-sizes.docx");

#[test]
fn sized_profile_preserves_effective_spans_and_reuses_geometry() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(
        engine.open_pages(DOCX).is_err(),
        "legacy profile stays strict"
    );
    let opened = engine.open_sized_pages(DOCX).unwrap();
    let geometry = opened.geometry();
    let spec = opened.spec();
    assert_eq!(
        (spec.width, spec.height, spec.left, spec.right),
        (4611, 5376, 640, 573)
    );
    let mut seen = [false; 2];
    for line in geometry.layout.paragraphs[0].iter() {
        for glyph in &line.glyphs {
            let large = (6..9).contains(&glyph.cluster);
            seen[usize::from(large)] = true;
            assert_eq!(glyph.font_size, if large { 1248 } else { 672 });
        }
        assert_eq!(
            line.font_size,
            line.glyphs.iter().map(|g| g.font_size).max().unwrap()
        );
    }
    assert_eq!(seen, [true, true]);
    assert!(
        geometry
            .visual_position(
                TextPoint {
                    paragraph: 0,
                    offset: 7
                },
                Affinity::Downstream,
                None
            )
            .is_none()
    );
    let mut reference = LayoutSession::new(FONT.to_vec(), 672).unwrap();
    let uniform = reference.layout_pages(&["office".into()], spec).unwrap();
    assert_eq!(geometry.layout.paragraphs[1], uniform.layout.paragraphs[0]);
    let warm = engine.open_sized_pages(DOCX).unwrap();
    assert_eq!(warm.geometry().layout.reuse.line_hits, 3);
    assert_eq!(warm.geometry().layout.reuse.page_hits, geometry.rows.len());
    assert_eq!(warm.geometry().rows, geometry.rows);
}

#[test]
fn sized_draft_reflows_and_reopens_with_the_same_layout() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(
        engine.open_sized_working_pages(DOCX, 0).is_err(),
        "drawable mixed runs are not editable"
    );
    let mut draft = engine.open_sized_working_pages(DOCX, 2).unwrap();
    let caret = draft
        .geometry()
        .visual_position(
            TextPoint {
                paragraph: 2,
                offset: 13,
            },
            Affinity::Downstream,
            None,
        )
        .unwrap();
    let edited = draft
        .apply(&mut engine, &caret, &caret, " well")
        .unwrap()
        .unwrap();
    assert_eq!(edited.point.offset, 18);
    let exported = draft.export_docx(draft.geometry()).unwrap();
    let mut cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0).unwrap();
    let reopened = cold.open_sized_pages(&exported).unwrap();
    assert_eq!(draft.geometry().rows, reopened.geometry().rows);
    assert_eq!(
        draft.geometry().layout.paragraphs,
        reopened.geometry().layout.paragraphs
    );
    assert_eq!(draft.geometry().layout.reuse.line_hits, 2);
}

#[test]
fn one_shot_previews_do_not_promise_that_a_new_grapheme_can_be_laid_out() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let source = engine.open_sized_pages(DOCX).unwrap();
    for (paragraph, offset, different_sizes) in [(0, 6, true), (1, 2, false)] {
        let caret = source
            .geometry()
            .caret_box(TextPoint { paragraph, offset }, Affinity::Upstream)
            .unwrap();
        assert_eq!(
            source.geometry().hit_test(caret.page, caret.x, caret.top),
            Some((paragraph, offset))
        );
        let bytes = source
            .preview_insert(caret.page, caret.x, caret.top, "\u{301}")
            .unwrap();
        match engine.open_sized_pages(&bytes) {
            Err(error) if different_sizes => assert!(error.contains("grapheme"), "{error}"),
            Ok(_) if !different_sizes => (),
            _ => panic!("unexpected size-profile outcome for paragraph {paragraph}"),
        }
    }
}

#[test]
fn direct_run_size_survives_delete_to_empty_and_reinsert() {
    let source = ImportedDocument::open(DOCX).unwrap();
    let BodyBlock::Paragraph(paragraph) = &source.body()[2] else {
        unreachable!()
    };
    let [ImportedInlineNode::Run(run)] = paragraph.inline_structure.as_slice() else {
        unreachable!()
    };
    let marked = source
        .preview_edits(EditBatch {
            inline_edits: &[InlineEdit {
                target: run.anchor.clone(),
                action: InlineAction::PatchFormat {
                    set: Box::new(RunFormat::default().with_size(19.5)),
                    clear: vec![],
                },
            }],
            ..Default::default()
        })
        .unwrap()
        .to_docx()
        .unwrap();
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut draft = engine.open_sized_working_pages(&marked, 2).unwrap();
    let original = draft.geometry().clone();
    let position = |offset| {
        original
            .visual_position(
                TextPoint {
                    paragraph: 2,
                    offset,
                },
                Affinity::Downstream,
                None,
            )
            .unwrap()
    };
    let empty = draft
        .apply(&mut engine, &position(0), &position(13), "")
        .unwrap()
        .unwrap();
    assert_eq!(draft.geometry().layout.paragraphs[2][0].font_size, 672);
    draft
        .apply(&mut engine, &empty, &empty, "New")
        .unwrap()
        .unwrap();
    let edited = draft.geometry().clone();
    assert_eq!(edited.layout.paragraphs[2][0].font_size, 1248);
    let bytes = draft.export_docx(&edited).unwrap();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_sized_pages(&bytes)
        .unwrap();
    assert_eq!(cold.geometry().rows, edited.rows);
    assert_eq!(cold.geometry().layout.paragraphs, edited.layout.paragraphs);
    draft.cancel(&mut engine, &edited).unwrap();
    assert_eq!(draft.export_docx(draft.geometry()).unwrap(), marked);
}
