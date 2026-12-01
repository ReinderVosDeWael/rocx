use std::sync::Arc;

use rocx::{
    NumberingReference,
    editor::{BodyBlock, EditBatch, ImportedDocument, NumberingEdit, ResourceEdit, TextInsertion},
};
use rocx_layout::{Affinity, LayoutSession, ListLabel, PhysicalSnapshot, TextPoint};

const INPUT: &[u8] = include_bytes!("fixtures/physical-decimal-lists.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

fn labels(snapshot: &PhysicalSnapshot) -> Vec<&ListLabel> {
    (0..snapshot.rows.len())
        .flat_map(|page| snapshot.page_list_labels(page).unwrap())
        .collect()
}

#[test]
fn roman_case_changes_reuse_body_pages_with_independent_instance_counts() {
    let upper = include_bytes!("fixtures/physical-roman-lists.docx");
    let lower = include_bytes!("fixtures/physical-roman-lists-lower.docx");
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(upper).unwrap();
    let after = session.open_sized_section_pages(lower).unwrap();
    let names = |snapshot: &PhysicalSnapshot| {
        labels(snapshot)
            .iter()
            .map(|label| label.text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(before.geometry()), ["IV.", "V.", "IV.", "VI.", "V."]);
    assert_eq!(names(after.geometry()), ["iv.", "v.", "iv.", "vi.", "v."]);
    assert_eq!(
        after.geometry().layout.reuse.page_hits,
        before.geometry().rows.len()
    );
    for (a, b) in before.geometry().rows.iter().zip(&after.geometry().rows) {
        assert!(Arc::ptr_eq(a, b));
    }
}

#[test]
fn alphabetic_rollover_repaints_without_changing_body_source_offsets() {
    let upper = include_bytes!("fixtures/physical-letter-lists.docx");
    let lower = include_bytes!("fixtures/physical-letter-lists-lower.docx");
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(upper).unwrap();
    let after = session.open_sized_section_pages(lower).unwrap();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_sized_section_pages(lower)
        .unwrap();
    let warm = after.geometry();
    let names = |snapshot: &PhysicalSnapshot| {
        labels(snapshot)
            .iter()
            .map(|label| (label.paragraph, label.text.clone()))
            .collect::<Vec<_>>()
    };
    for (snapshot, expected) in [
        (before.geometry(), ["Z.", "AA.", "Z.", "BB.", "AA."]),
        (warm, ["z.", "aa.", "z.", "bb.", "aa."]),
    ] {
        assert_eq!(
            names(snapshot),
            [1, 3, 4, 5, 6]
                .into_iter()
                .zip(expected.map(str::to_owned))
                .collect::<Vec<_>>()
        );
        assert!(snapshot.layout.paragraphs[3].len() > 1);
        for (page, rows) in snapshot.rows.iter().enumerate() {
            for label in snapshot.page_list_labels(page).unwrap() {
                let row = rows
                    .iter()
                    .find(|row| row.paragraph == label.paragraph && row.line == 0)
                    .unwrap();
                assert_eq!(label.baseline, row.baseline);
                assert!(label.x < row.x);
                assert_eq!(snapshot.hit_test(page, label.x, row.top), None);
                assert_eq!(
                    snapshot.hit_test(page, row.x, row.top),
                    Some((row.paragraph, 0))
                );
            }
        }
    }
    assert_eq!(warm.layout.reuse.page_hits, warm.rows.len());
    for (old, reused) in before.geometry().rows.iter().zip(&warm.rows) {
        assert!(Arc::ptr_eq(old, reused));
    }
    assert_eq!(warm.rows, cold.geometry().rows);
    assert_eq!(labels(warm), labels(cold.geometry()));

    let caret = warm
        .caret_box(
            TextPoint {
                paragraph: 3,
                offset: 5,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(warm.hit_test(caret.page, caret.x, caret.top), Some((3, 5)));
    let edited = after
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let source = ImportedDocument::open(lower).unwrap();
    let BodyBlock::Paragraph(paragraph) = &source.body()[3] else {
        unreachable!()
    };
    let oracle = source
        .preview_edits(EditBatch {
            text_insertions: &[TextInsertion {
                target: paragraph.anchor.clone(),
                position: 5,
                text: "!".into(),
            }],
            ..Default::default()
        })
        .unwrap()
        .to_docx()
        .unwrap();
    assert_eq!(edited, oracle);
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(names(warm), names(reopened.geometry()));
}

#[test]
fn renumbering_repaints_labels_even_when_all_body_pages_are_reused() {
    let source = ImportedDocument::open(INPUT).unwrap();
    let BodyBlock::Paragraph(first_item) = &source.body()[1] else {
        unreachable!()
    };
    let revision = |edit| {
        source
            .preview_edits(EditBatch {
                resources: &[ResourceEdit::Numbering(edit)],
                ..Default::default()
            })
            .unwrap()
            .to_docx()
            .unwrap()
    };
    let moved = revision(NumberingEdit::Paragraph {
        target: first_item.anchor.clone(),
        value: Some(NumberingReference { id: 2, level: 0 }),
    });
    let unsupported = revision(NumberingEdit::InstanceStart {
        num_id: 1,
        level: 0,
        start: Some(9),
    });
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(INPUT).unwrap();
    assert!(session.open_sized_section_pages(&unsupported).is_err());
    let warm = session.open_sized_section_pages(&moved).unwrap();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_sized_section_pages(&moved)
        .unwrap();
    let snapshot = warm.geometry();
    assert_eq!(snapshot.layout.reuse.page_hits, snapshot.rows.len());
    for (before, after) in before.geometry().rows.iter().zip(&snapshot.rows) {
        assert!(Arc::ptr_eq(before, after));
    }
    assert_eq!(labels(snapshot), labels(cold.geometry()));
    assert_eq!(
        labels(snapshot)
            .iter()
            .map(|label| label.text.as_str())
            .collect::<Vec<_>>(),
        ["1.", "1.", "2.", "2.", "3."],
    );
}

#[test]
fn direct_decimal_instances_repeat_independently_without_changing_scalar_carets() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(INPUT).is_err());
    let opened = session.open_sized_section_pages(INPUT).unwrap();
    let snapshot = opened.geometry();
    assert_eq!(
        labels(snapshot)
            .iter()
            .map(|label| (label.paragraph, label.text.as_str()))
            .collect::<Vec<_>>(),
        [(1, "1."), (3, "2."), (4, "1."), (5, "3."), (6, "2.")]
    );
    assert!(snapshot.layout.paragraphs[3].len() > 1);
    for (page, rows) in snapshot.rows.iter().enumerate() {
        for row in rows.iter().filter(|row| row.paragraph == 3) {
            assert_eq!(row.x, 2560);
        }
        for label in snapshot.page_list_labels(page).unwrap() {
            assert_eq!(label.x, 1024);
            assert!(label.glyphs.iter().all(|glyph| glyph.font_size == 768));
            let row = rows
                .iter()
                .find(|row| row.paragraph == label.paragraph && row.line == 0)
                .unwrap();
            assert_eq!(label.baseline, row.baseline);
            assert_eq!(snapshot.hit_test(page, label.x, row.top), None);
            assert_eq!(
                snapshot.hit_test(page, row.x, row.top),
                Some((row.paragraph, 0))
            );
        }
    }
    assert!(snapshot.page_list_labels(snapshot.rows.len()).is_none());

    let warm = session.open_sized_section_pages(INPUT).unwrap();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_sized_section_pages(INPUT)
        .unwrap();
    assert_eq!(labels(snapshot), labels(warm.geometry()));
    assert_eq!(labels(snapshot), labels(cold.geometry()));
    assert_eq!(snapshot.rows, cold.geometry().rows);
    for (old, reused) in snapshot.rows.iter().zip(&warm.geometry().rows) {
        assert!(Arc::ptr_eq(old, reused));
    }

    let caret = snapshot
        .caret_box(
            TextPoint {
                paragraph: 3,
                offset: 5,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(
        snapshot.hit_test(caret.page, caret.x, caret.top),
        Some((3, 5))
    );
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let source = ImportedDocument::open(INPUT).unwrap();
    let BodyBlock::Paragraph(paragraph) = &source.body()[3] else {
        unreachable!()
    };
    let oracle = source
        .preview_edits(EditBatch {
            text_insertions: &[TextInsertion {
                target: paragraph.anchor.clone(),
                position: 5,
                text: "!".into(),
            }],
            ..Default::default()
        })
        .unwrap()
        .to_docx()
        .unwrap();
    assert_eq!(edited, oracle);
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    let numbers = |snapshot: &PhysicalSnapshot| {
        labels(snapshot)
            .iter()
            .map(|label| (label.paragraph, label.text.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(numbers(snapshot), numbers(reopened.geometry()));
}
