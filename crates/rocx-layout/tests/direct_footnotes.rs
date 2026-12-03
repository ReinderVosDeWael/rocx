use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const SHORT: &[u8] = include_bytes!("fixtures/physical-direct-footnote.docx");
const LONG: &[u8] = include_bytes!("fixtures/physical-direct-footnote-long.docx");
const PARAGRAPHS: &[u8] = include_bytes!("fixtures/physical-footnote-paragraphs.docx");
const HARD_BREAK: &[u8] = include_bytes!("fixtures/physical-footnote-hard-break.docx");
const PARAGRAPHS_OVERFLOW: &[u8] =
    include_bytes!("fixtures/physical-footnote-paragraphs-overflow.docx");
const STACKED: &[u8] = include_bytes!("fixtures/physical-multiple-footnotes.docx");
const SPILL: &[u8] = include_bytes!("fixtures/physical-multiple-footnotes-spill.docx");
const REPAINT: &[u8] = include_bytes!("fixtures/physical-multiple-footnotes-repaint.docx");
const NUM_DECIMAL: &[u8] = include_bytes!("fixtures/physical-footnote-numbering-decimal.docx");
const NUM_LOWER: &[u8] = include_bytes!("fixtures/physical-footnote-numbering-lower-roman.docx");
const NUM_UPPER: &[u8] = include_bytes!("fixtures/physical-footnote-numbering-upper-roman.docx");

#[test]
fn authored_numbers_paint_the_same_label_in_body_and_story_without_body_scalars() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut marker_oracle = LayoutSession::new(FONT.to_vec(), 512).unwrap();
    let mut story_oracle = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    for (source, labels) in [
        (NUM_DECIMAL, ["7", "8"]),
        (NUM_LOWER, ["vii", "viii"]),
        (NUM_UPPER, ["VII", "VIII"]),
    ] {
        let opened = session.open_sized_section_pages(source).unwrap();
        let geometry = opened.geometry();
        let notes: Vec<_> = (0..geometry.rows.len())
            .flat_map(|page| {
                geometry
                    .page_footnotes(page)
                    .unwrap()
                    .iter()
                    .map(move |note| (page, note))
            })
            .collect();
        assert_eq!(notes.len(), 2);
        for (i, (page, note)) in notes.into_iter().enumerate() {
            let layout = geometry.page_metrics(page).unwrap().spec;
            let width = layout.width - layout.left - layout.right;
            assert_eq!(
                (note.source_id.as_str(), note.number, note.paragraph),
                (["9", "2"][i], 7 + i, i)
            );
            assert_eq!(
                note.marker,
                marker_oracle
                    .layout(&[labels[i].into()], width, 16)
                    .unwrap()
                    .paragraphs[0]
            );
            assert_eq!(
                note.story.layout.paragraphs,
                story_oracle
                    .layout(
                        &[format!("{} {}", labels[i], ["Note", "Alpha A"][i])],
                        width,
                        16
                    )
                    .unwrap()
                    .paragraphs
            );
            let end = geometry
                .caret_box(
                    TextPoint {
                        paragraph: i,
                        offset: 3,
                    },
                    Affinity::Upstream,
                )
                .unwrap();
            assert_eq!(note.marker_x - end.x, 64);
            assert_eq!(geometry.hit_test(page, note.marker_x, end.top), None);
            assert!(
                geometry
                    .caret_box(
                        TextPoint {
                            paragraph: i,
                            offset: 4
                        },
                        Affinity::Upstream
                    )
                    .is_none()
            );
        }
    }
}

#[test]
fn authored_format_reflows_only_if_it_changes_the_note_reservation() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let decimal = session.open_sized_section_pages(NUM_DECIMAL).unwrap();
    let lower = session.open_sized_section_pages(NUM_LOWER).unwrap();
    let upper = session.open_sized_section_pages(NUM_UPPER).unwrap();
    let cold = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(NUM_UPPER)
        .unwrap();
    let (decimal, lower, upper, cold) = (
        decimal.geometry(),
        lower.geometry(),
        upper.geometry(),
        cold.geometry(),
    );
    assert_eq!(decimal.page_footnotes(0).unwrap().len(), 2);
    assert_eq!(lower.page_footnotes(0).unwrap().len(), 1);
    assert_eq!(lower.page_footnote(1).unwrap().number, 8);
    assert_eq!(lower.page_footnote(1).unwrap().story.rows.len(), 2);
    assert_eq!(lower.layout.reuse.line_hits, 3);
    assert_eq!(upper.layout.reuse.line_hits, 3);
    assert!(lower.layout.reuse.page_hits < lower.rows.len());
    assert_eq!(upper.layout.reuse.page_hits, upper.rows.len());
    assert!(std::sync::Arc::ptr_eq(&lower.rows[1], &upper.rows[1]));
    assert_eq!(upper.rows, cold.rows);
    for page in 0..upper.rows.len() {
        let upper_note = upper.page_footnote(page).unwrap();
        let lower_note = lower.page_footnote(page).unwrap();
        let cold_note = cold.page_footnote(page).unwrap();
        assert_ne!(upper_note.marker, lower_note.marker);
        assert_eq!(upper_note.marker, cold_note.marker);
        assert_eq!(upper_note.story.rows, cold_note.story.rows);
        assert_eq!(
            upper_note.story.layout.paragraphs,
            cold_note.story.layout.paragraphs
        );
    }
}

#[test]
fn rejected_numbering_preserves_displayed_geometry_and_does_not_poison_retry() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let original = session.open_sized_section_pages(NUM_DECIMAL).unwrap();
    for (bytes, message) in [
        (
            &include_bytes!("fixtures/physical-footnote-numbering-overflow.docx")[..],
            "footnote numbering exceeds the u32 range",
        ),
        (
            &include_bytes!("fixtures/physical-footnote-numbering-roman-range.docx")[..],
            "Roman footnote counters must be in 1–3999",
        ),
        (
            &include_bytes!("fixtures/physical-footnote-numbering-wide-marker.docx")[..],
            "footnote marker does not fit the body row",
        ),
        (
            &include_bytes!("fixtures/physical-footnote-numbering-restart.docx")[..],
            "only continuous footnote numbering is supported",
        ),
    ] {
        assert!(
            session
                .open_sized_section_pages(bytes)
                .err()
                .expect("invalid numbering should be rejected")
                .contains(message)
        );
    }
    let retried = session.open_sized_section_pages(NUM_DECIMAL).unwrap();
    assert_eq!(retried.geometry().rows, original.geometry().rows);
    assert_eq!(original.geometry().page_footnote(0).unwrap().number, 7);
    assert_eq!(
        retried.geometry().layout.reuse.page_hits,
        original.geometry().rows.len()
    );
}

#[test]
fn notes_stack_in_reference_order_and_spill_with_their_own_body_rows() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let original = session.open_sized_section_pages(STACKED).unwrap();
    let same_height = session.open_sized_section_pages(REPAINT).unwrap();
    let spilled = session.open_sized_section_pages(SPILL).unwrap();
    let cold = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(SPILL)
        .unwrap();
    let original = original.geometry();
    let updated = same_height.geometry();
    let notes = original.page_footnotes(0).unwrap();
    assert_eq!(
        notes
            .iter()
            .map(|n| (n.source_id.as_str(), n.number, n.paragraph))
            .collect::<Vec<_>>(),
        [("9", 1, 0), ("2", 2, 1)]
    );
    assert_eq!(original.page_footnote(0).unwrap().source_id, "9");
    assert_eq!(
        notes[1].story.rows[0].top - notes[0].story.rows.last().unwrap().bottom,
        128
    );
    assert!(original.page_footnotes(1).unwrap().is_empty());
    assert!(original.page_footnotes(2).is_none());
    assert_eq!(updated.layout.reuse.page_hits, 2);
    assert!(std::sync::Arc::ptr_eq(&original.rows[0], &updated.rows[0]));
    assert_ne!(
        notes[1].story.layout.paragraphs,
        updated.page_footnotes(0).unwrap()[1]
            .story
            .layout
            .paragraphs
    );
    let warm = spilled.geometry();
    assert_eq!(warm.layout.reuse.line_hits, 3);
    assert_eq!(warm.rows, cold.geometry().rows);
    for (page, (id, number, paragraph)) in [("9", 1, 0), ("2", 2, 1)].into_iter().enumerate() {
        let [note] = warm.page_footnotes(page).unwrap() else {
            panic!("one note per sheet expected")
        };
        let fresh = cold.geometry().page_footnote(page).unwrap();
        assert_eq!(
            (note.source_id.as_str(), note.number, note.paragraph),
            (id, number, paragraph)
        );
        assert_eq!(note.story.rows, fresh.story.rows);
        assert_eq!(note.story.layout.paragraphs, fresh.story.layout.paragraphs);
        let row = &note.story.rows[0];
        assert_eq!(warm.hit_test(page, row.x, row.top), None);
        let reference = &warm.rows[page][0];
        assert_eq!(reference.paragraph, paragraph);
        assert!(
            spilled
                .preview_insert(page, reference.x, reference.top, "!")
                .unwrap_err()
                .contains("read-only")
        );
    }
}

#[test]
fn changed_note_height_revalidates_body_fit_without_rewrapping_body() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let short = session.open_sized_section_pages(SHORT).unwrap();
    let long = session.open_sized_section_pages(LONG).unwrap();
    let a = short.geometry();
    let b = long.geometry();
    let rows = |geometry: &rocx_layout::PhysicalSnapshot| {
        geometry
            .rows
            .iter()
            .map(|rows| rows.iter().map(|row| row.paragraph).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(a), [vec![0, 1], vec![2]]);
    assert_eq!(rows(b), [vec![0], vec![1], vec![2]]);
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    assert_eq!(b.layout.reuse.line_hits, 3);
    assert_eq!(b.layout.reuse.page_hits, 1);
    let note = b.page_footnote(1).unwrap();
    assert!(b.page_footnote(0).is_none());
    assert_eq!(note.source_id, "1");
    assert_eq!(note.story.rows.len(), 2);
    let first = &note.story.rows[0];
    assert_eq!(b.hit_test(1, first.x, first.top), None);
    assert!(
        note.marker_x
            > b.caret_box(
                TextPoint {
                    paragraph: 1,
                    offset: 3
                },
                Affinity::Upstream
            )
            .unwrap()
            .x
    );
    assert!(
        b.caret_box(
            TextPoint {
                paragraph: 1,
                offset: 4
            },
            Affinity::Upstream
        )
        .is_none()
    );
    let body = &b.rows[1][0];
    assert!(
        long.preview_insert(1, body.x, body.top, "!")
            .unwrap_err()
            .contains("footnote reference paragraphs are read-only")
    );
    let restored = session.open_sized_section_pages(SHORT).unwrap();
    assert_eq!(rows(restored.geometry()), rows(a));
}

#[test]
fn note_hard_break_uses_one_story_paragraph_and_preserves_body_placement() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let separate = session.open_sized_section_pages(PARAGRAPHS).unwrap();
    let hard_break = session.open_sized_section_pages(HARD_BREAK).unwrap();
    let after = hard_break.geometry();
    let mut cold_session = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0).unwrap();
    let cold = cold_session.open_sized_section_pages(HARD_BREAK).unwrap();
    assert_eq!(after.rows, separate.geometry().rows);
    assert_eq!(after.rows, cold.geometry().rows);
    let note = after.page_footnote(1).unwrap();
    assert_eq!(
        note.story.rows,
        cold.geometry().page_footnote(1).unwrap().story.rows
    );
    let [first, second] = note.story.rows.as_slice() else {
        panic!("expected two hard rows in the note band");
    };
    assert_eq!(
        [
            (first.paragraph, first.line),
            (second.paragraph, second.line)
        ],
        [(0, 0), (0, 1)]
    );
    assert_eq!(first.bottom, second.top);
    assert_eq!(note.story.layout.paragraphs[0][1].start, 7);
    for row in [first, second] {
        assert_eq!(after.hit_test(1, row.x, row.baseline), None);
    }
}

#[test]
fn note_paragraphs_reserve_and_paint_one_band_without_adding_source_offsets() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let single = session.open_sized_section_pages(SHORT).unwrap();
    let multi = session.open_sized_section_pages(PARAGRAPHS).unwrap();
    let warm = multi.geometry();
    let mut oracle = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let cold = oracle.open_sized_section_pages(PARAGRAPHS).unwrap();
    assert_eq!(warm.rows, cold.geometry().rows);
    assert_eq!(warm.layout.paragraphs, single.geometry().layout.paragraphs);
    assert_eq!(warm.layout.reuse.line_hits, 3);
    assert_eq!(single.geometry().rows[0][1].paragraph, 1);
    assert_eq!(
        warm.rows
            .iter()
            .map(|rows| rows.iter().map(|row| row.paragraph).collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        [vec![0], vec![1], vec![2]]
    );
    assert!(warm.page_footnotes(0).unwrap().is_empty());
    assert!(warm.page_footnotes(2).unwrap().is_empty());
    let [note] = warm.page_footnotes(1).unwrap() else {
        panic!("both paragraphs should belong to a single note");
    };
    assert_eq!(
        (note.source_id.as_str(), note.number, note.paragraph),
        ("1", 1, 1)
    );
    assert_eq!(
        note.marker,
        single.geometry().page_footnote(0).unwrap().marker
    );
    assert_eq!(
        note.story.rows,
        cold.geometry().page_footnote(1).unwrap().story.rows
    );
    let spec = warm.page_metrics(1).unwrap().spec;
    let expected = oracle
        .layout(
            &["1 Note".into(), "Delta".into()],
            spec.width - spec.left - spec.right,
            16,
        )
        .unwrap();
    assert_eq!(note.story.layout.paragraphs, expected.paragraphs);
    let [first, second] = note.story.rows.as_slice() else {
        panic!("one row per note paragraph expected");
    };
    assert_eq!(
        [
            (first.paragraph, first.line),
            (second.paragraph, second.line)
        ],
        [(0, 0), (1, 0)]
    );
    assert_eq!(first.bottom, second.top);
    assert_eq!(second.bottom, spec.height - spec.bottom);
    assert!(warm.rows[1][0].bottom + 128 <= first.top);
    for row in [first, second] {
        assert_eq!(warm.hit_test(1, row.x, row.baseline), None);
        assert!(multi.preview_insert(1, row.x, row.baseline, "!").is_err());
    }
    let body_end = TextPoint {
        paragraph: 1,
        offset: 3,
    };
    let caret = warm.caret_box(body_end, Affinity::Upstream).unwrap();
    assert_eq!(caret.page, 1);
    assert_eq!(note.marker_x - caret.x, 64);
    assert_eq!(warm.hit_test(1, note.marker_x, note.marker_baseline), None);
    assert!(
        warm.caret_box(
            TextPoint {
                offset: 4,
                ..body_end
            },
            Affinity::Upstream
        )
        .is_none()
    );
    assert!(
        multi
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap_err()
            .contains("read-only")
    );

    let neighbor = warm
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = multi
        .preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    let unchanged = reopened.geometry().page_footnote(1).unwrap();
    assert_eq!(unchanged.story.rows, note.story.rows);
    assert_eq!(
        unchanged.story.layout.paragraphs,
        note.story.layout.paragraphs
    );

    assert!(
        session
            .open_sized_section_pages(PARAGRAPHS_OVERFLOW)
            .err()
            .expect("oversized note must not be partially painted")
            .contains("story rows do not fit on one page within the band")
    );
}
