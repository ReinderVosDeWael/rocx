use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const SHORT: &[u8] = include_bytes!("fixtures/physical-direct-footnote.docx");
const LONG: &[u8] = include_bytes!("fixtures/physical-direct-footnote-long.docx");
const STACKED: &[u8] = include_bytes!("fixtures/physical-multiple-footnotes.docx");
const SPILL: &[u8] = include_bytes!("fixtures/physical-multiple-footnotes-spill.docx");
const REPAINT: &[u8] = include_bytes!("fixtures/physical-multiple-footnotes-repaint.docx");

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
