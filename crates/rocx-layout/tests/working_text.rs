use std::sync::Arc;

use rocx::editor::{BodyBlock, EditBatch, ImportedDocument, TextRangeEdit};
use rocx_layout::{
    Affinity, LayoutSession, PhysicalSnapshot, TextPoint, VisualPosition, plain_section,
};

const INPUT: &[u8] = include_bytes!("fixtures/working-text.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

fn session() -> LayoutSession {
    LayoutSession::new(FONT.to_vec(), 768).unwrap()
}

fn at(snapshot: &PhysicalSnapshot, paragraph: usize, offset: u32) -> VisualPosition {
    snapshot
        .visual_position(TextPoint { paragraph, offset }, Affinity::Downstream, None)
        .unwrap()
}

#[test]
fn draft_reuses_live_wraps_when_the_paragraph_cache_cannot_hold_them() {
    let mut probe = session();
    probe.open_working_pages(INPUT, 0).unwrap();
    let budget = probe.cache_stats().estimated_bytes / 2;
    let mut engine = LayoutSession::with_cache_budget(FONT.to_vec(), 768, budget).unwrap();
    let mut draft = engine.open_working_pages(INPUT, 0).unwrap();
    let old = Arc::clone(draft.geometry());
    let count = old.layout.paragraphs.len();
    assert!((1..count).contains(&engine.cache_stats().paragraphs));
    assert_eq!(engine.cache_stats().budget_bytes, budget);

    let pos = at(&old, 0, 5);
    draft.apply(&mut engine, &pos, &pos, " more text").unwrap();
    let edited = Arc::clone(draft.geometry());
    assert_eq!(edited.layout.reuse.shaped_hits, 0);
    assert_eq!(edited.layout.reuse.line_hits, count - 1);
    assert!(engine.cache_stats().estimated_bytes <= budget);
    for (before, after) in old.layout.paragraphs[1..]
        .iter()
        .zip(&edited.layout.paragraphs[1..])
    {
        assert!(Arc::ptr_eq(before, after));
    }
    let export = draft.export_docx(&edited).unwrap();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_pages(&export)
        .unwrap();
    assert_eq!(edited.rows, cold.geometry().rows);
    assert_eq!(edited.layout.paragraphs, cold.geometry().layout.paragraphs);

    engine.clear_caches();
    draft.cancel(&mut engine, &edited).unwrap();
    assert_eq!(draft.geometry().layout.reuse.line_hits, count - 1);
    assert_eq!(draft.geometry().layout.reuse.page_hits, 0);
    assert_eq!(draft.geometry().rows, old.rows);
    assert_eq!(draft.geometry().layout.paragraphs, old.layout.paragraphs);
    assert_eq!(draft.export_docx(draft.geometry()).unwrap(), INPUT);
}

#[test]
fn repeated_scalar_edits_match_cold_geometry_and_export_from_original() {
    let original = ImportedDocument::open(INPUT).unwrap();
    let (mut expected_text, spec) = plain_section(&original).unwrap();
    let mut session = session();
    let mut draft = session.open_working_pages(INPUT, 0).unwrap();
    let original_geometry = draft.geometry().clone();
    let foreign_geometry = session
        .open_working_pages(INPUT, 0)
        .unwrap()
        .geometry()
        .clone();
    assert_eq!(
        draft.source_paragraphs(&original_geometry).unwrap(),
        ["Ae\u{301}😀B", "Keep", "", "two runs", "one\ntwo"]
    );
    assert!(draft.source_paragraphs(&foreign_geometry).is_err());
    assert_eq!(draft.export_docx(&original_geometry).unwrap(), INPUT);
    for (start, end, replacement, expected) in [
        (4, 4, " small words", "Ae\u{301}😀 small wordsB"),
        (3, 1, "o\u{301}", "Ao\u{301}😀 small wordsB"),
        (16, 17, "", "Ao\u{301}😀 small words"),
    ] {
        let old = draft.geometry().clone();
        let a = at(&old, 0, start);
        let b = at(&old, 0, end);
        let caret = draft
            .apply(&mut session, &a, &b, replacement)
            .unwrap()
            .unwrap();
        assert_eq!(
            caret.point.offset,
            start.min(end) + replacement.chars().count() as u32
        );
        assert!(draft.apply(&mut session, &a, &b, "").is_err());
        assert!(draft.export_docx(&old).is_err());
        assert!(draft.source_paragraphs(&old).is_err());
        expected_text[0] = expected.into();
        assert_eq!(
            draft.source_paragraphs(draft.geometry()).unwrap(),
            expected_text
        );
        let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
            .unwrap()
            .layout_pages(&expected_text, spec)
            .unwrap();
        assert_eq!(draft.geometry().rows, cold.rows);
        assert_eq!(draft.geometry().layout.paragraphs, cold.layout.paragraphs);
        assert!(draft.geometry().layout.reuse.line_hits >= 4);
    }
    let BodyBlock::Paragraph(p) = &original.body()[0] else {
        unreachable!()
    };
    let native = original
        .preview_edits(EditBatch {
            ranges: &[TextRangeEdit {
                target: p.anchor.clone(),
                start: 0,
                end: 5,
                text: expected_text[0].clone(),
            }],
            ..Default::default()
        })
        .unwrap()
        .to_docx()
        .unwrap();
    assert_eq!(draft.export_docx(draft.geometry()).unwrap(), native);
    let edited = draft.geometry().clone();
    draft.cancel(&mut session, &edited).unwrap();
    assert_eq!(draft.geometry().rows, original_geometry.rows);
    assert!(draft.export_docx(&original_geometry).is_err());
    assert_eq!(
        draft.source_paragraphs(draft.geometry()).unwrap(),
        ["Ae\u{301}😀B", "Keep", "", "two runs", "one\ntwo"]
    );
    assert_eq!(draft.export_docx(draft.geometry()).unwrap(), INPUT);
}

#[test]
fn no_op_and_rejection_retain_geometry_and_empty_drafts_are_editable() {
    let mut engine = session();
    for index in [3, 4, 5] {
        assert!(engine.open_working_pages(INPUT, index).is_err());
    }
    let mut draft = engine.open_working_pages(INPUT, 0).unwrap();
    let old = draft.geometry().clone();
    let a = at(&old, 0, 0);
    let b = at(&old, 0, 5);
    assert!(draft.apply(&mut engine, &a, &a, "").unwrap().is_none());
    assert!(
        draft
            .apply(&mut engine, &a, &b, "Ae\u{301}😀B")
            .unwrap()
            .is_none()
    );
    assert!(draft.apply(&mut engine, &a, &b, "\n").is_err());
    assert!(draft.apply(&mut engine, &a, &b, "א").is_err());
    assert!(draft.apply(&mut engine, &at(&old, 1, 0), &b, "A").is_err());
    assert!(draft.apply(&mut session(), &a, &b, "A").is_err());
    assert!(Arc::ptr_eq(&old, draft.geometry()));
    assert_eq!(draft.source_paragraphs(&old).unwrap()[0], "Ae\u{301}😀B");
    let caret = draft.apply(&mut engine, &a, &b, "").unwrap().unwrap();
    assert_eq!(caret.point.offset, 0);
    let empty_docx = draft.export_docx(draft.geometry()).unwrap();
    assert_eq!(
        plain_section(&ImportedDocument::open(&empty_docx).unwrap())
            .unwrap()
            .0[0],
        ""
    );
    draft
        .apply(&mut engine, &caret, &caret, "Ae\u{301}😀B")
        .unwrap();
    assert_eq!(draft.export_docx(draft.geometry()).unwrap(), INPUT);

    let mut runless = engine.open_working_pages(INPUT, 2).unwrap();
    let caret = at(runless.geometry(), 2, 0);
    runless.apply(&mut engine, &caret, &caret, "A").unwrap();
    let fresh = runless.export_docx(runless.geometry()).unwrap();
    assert_eq!(
        plain_section(&ImportedDocument::open(&fresh).unwrap())
            .unwrap()
            .0[2],
        "A"
    );
}

#[test]
fn insertion_before_a_leading_mark_advances_to_a_real_caret() {
    let mut engine = session();
    let mut draft = engine.open_working_pages(INPUT, 2).unwrap();
    let begin = at(draft.geometry(), 2, 0);
    let mark = draft
        .apply(&mut engine, &begin, &begin, "\u{301}")
        .unwrap()
        .unwrap();
    assert_eq!(mark.point.offset, 1);
    let start = at(draft.geometry(), 2, 0);
    let combined = draft
        .apply(&mut engine, &start, &start, "e")
        .unwrap()
        .unwrap();
    assert_eq!(combined.point.offset, 2);
    assert!(
        draft
            .geometry()
            .visual_position(
                TextPoint {
                    paragraph: 2,
                    offset: 1
                },
                Affinity::Upstream,
                None,
            )
            .is_none()
    );
}
