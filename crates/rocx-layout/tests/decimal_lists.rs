use std::sync::Arc;

use rocx::{
    NumberingAlignment, NumberingLevel, NumberingReference, NumberingSuffix, ParagraphFormat,
    TabStop,
    editor::{BodyBlock, EditBatch, ImportedDocument, NumberingEdit, ResourceEdit, TextInsertion},
};
use rocx_layout::{Affinity, LayoutSession, ListLabel, PhysicalSnapshot, TextPoint};

const INPUT: &[u8] = include_bytes!("fixtures/physical-decimal-lists.docx");
const OVERRIDE: &[u8] = include_bytes!("fixtures/physical-decimal-start-override.docx");
const BULLETS: &[u8] = include_bytes!("fixtures/physical-bullet-lists.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

fn labels(snapshot: &PhysicalSnapshot) -> Vec<&ListLabel> {
    (0..snapshot.rows.len())
        .flat_map(|page| snapshot.page_list_labels(page).unwrap())
        .collect()
}

#[test]
fn literal_bullets_reuse_body_pages_and_are_not_source_text() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let decimal = session.open_sized_section_pages(INPUT).unwrap();
    let opened = session.open_sized_section_pages(BULLETS).unwrap();
    let warm = opened.geometry();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_sized_section_pages(BULLETS)
        .unwrap();
    assert_eq!(warm.layout.reuse.page_hits, warm.rows.len());
    for (old, reused) in decimal.geometry().rows.iter().zip(&warm.rows) {
        assert!(Arc::ptr_eq(old, reused));
    }
    assert_eq!(warm.rows, cold.geometry().rows);
    assert_eq!(labels(warm), labels(cold.geometry()));
    assert_eq!(
        labels(warm)
            .iter()
            .map(|label| (label.paragraph, label.text.as_str()))
            .collect::<Vec<_>>(),
        [(1, "•"), (3, "•"), (4, "•"), (5, "•"), (6, "•")]
    );
    assert!(warm.layout.paragraphs[3].len() > 1);
    for (page, rows) in warm.rows.iter().enumerate() {
        for label in warm.page_list_labels(page).unwrap() {
            let row = rows
                .iter()
                .find(|row| row.paragraph == label.paragraph && row.line == 0)
                .unwrap();
            assert_eq!((label.x, label.baseline), (1024, row.baseline));
            assert_eq!(label.glyphs.len(), 1);
            assert_ne!(label.glyphs[0].id, 0);
            assert_eq!(warm.hit_test(page, label.x, label.baseline), None);
            assert_eq!(
                warm.hit_test(page, row.x, row.top),
                Some((row.paragraph, 0))
            );
        }
    }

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
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let source = ImportedDocument::open(BULLETS).unwrap();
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
    assert_eq!(
        labels(reopened.geometry())
            .iter()
            .map(|label| label.text.as_str())
            .collect::<Vec<_>>(),
        ["•"; 5]
    );
}

#[test]
fn compiled_literal_bullet_requires_ink_to_fit_before_the_authored_tab() {
    let source = ImportedDocument::open(BULLETS).unwrap();
    let authored = |hanging| {
        let level = NumberingLevel::default()
            .with_start(7)
            .with_format("bullet")
            .with_text("•")
            .with_suffix(NumberingSuffix::Tab)
            .with_alignment(NumberingAlignment::Left)
            .with_paragraph_format(
                ParagraphFormat::default()
                    .with_left_indent(30.)
                    .with_first_line_indent(hanging)
                    .with_tab_stops(vec![TabStop::default().with_position(30.)]),
            );
        source
            .preview_edits(EditBatch {
                resources: &[ResourceEdit::Numbering(NumberingEdit::AbstractLevel {
                    abstract_id: 0,
                    level: 0,
                    value: Some(Box::new(level)),
                })],
                ..Default::default()
            })
            .unwrap()
            .to_docx()
            .unwrap()
    };
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let fixture = session.open_sized_section_pages(BULLETS).unwrap();
    let compiled = session.open_sized_section_pages(&authored(-24.)).unwrap();
    assert_eq!(compiled.geometry().rows, fixture.geometry().rows);
    assert_eq!(labels(compiled.geometry()), labels(fixture.geometry()));
    let error = session
        .open_sized_section_pages(&authored(-1.))
        .err()
        .expect("a 1-point gutter cannot fit the bullet");
    assert!(
        error.contains("list label does not fit before its tab stop"),
        "{error}"
    );
}

#[test]
fn literal_bullet_requires_a_glyph_in_the_pinned_face() {
    let ascii_font = include_bytes!("fonts/NotoSans-subset.ttf");
    let mut session = LayoutSession::new(ascii_font.to_vec(), 768).unwrap();
    session.open_sized_section_pages(INPUT).unwrap();
    let error = session
        .open_sized_section_pages(BULLETS)
        .err()
        .expect("the ASCII-only face cannot paint U+2022");
    assert!(error.contains("missing font glyph"), "{error}");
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
    let override_edit = revision(NumberingEdit::InstanceStart {
        num_id: 1,
        level: 0,
        start: Some(9),
    });
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(INPUT).unwrap();
    let edited = session.open_sized_section_pages(&override_edit).unwrap();
    assert_eq!(
        labels(edited.geometry())
            .iter()
            .map(|label| label.text.as_str())
            .collect::<Vec<_>>(),
        ["9.", "10.", "1.", "11.", "2."],
    );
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
fn instance_start_override_repaints_only_its_own_decimal_sequence() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(INPUT).unwrap();
    let after = session.open_sized_section_pages(OVERRIDE).unwrap();
    let cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0)
        .unwrap()
        .open_sized_section_pages(OVERRIDE)
        .unwrap();
    let snapshot = after.geometry();
    assert_eq!(snapshot.layout.reuse.page_hits, snapshot.rows.len());
    assert_eq!(snapshot.rows, cold.geometry().rows);
    assert_eq!(labels(snapshot), labels(cold.geometry()));
    assert_eq!(
        labels(snapshot)
            .into_iter()
            .map(|label| (label.paragraph, label.text.as_str()))
            .collect::<Vec<_>>(),
        [(1, "7."), (3, "8."), (4, "1."), (5, "9."), (6, "2.")],
    );
    for (old, new) in before.geometry().rows.iter().zip(&snapshot.rows) {
        assert!(Arc::ptr_eq(old, new));
    }
    let position = TextPoint {
        paragraph: 3,
        offset: 5,
    };
    let caret = snapshot.caret_box(position, Affinity::Downstream).unwrap();
    assert_eq!(
        snapshot.hit_test(caret.page, caret.x, caret.top),
        Some((3, 5))
    );
    let edited = after
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(
        labels(reopened.geometry())
            .iter()
            .map(|label| &label.text)
            .collect::<Vec<_>>(),
        labels(snapshot)
            .iter()
            .map(|label| &label.text)
            .collect::<Vec<_>>()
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
