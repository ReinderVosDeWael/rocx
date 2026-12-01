use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const SHORT: &[u8] = include_bytes!("fixtures/physical-direct-footnote.docx");
const LONG: &[u8] = include_bytes!("fixtures/physical-direct-footnote-long.docx");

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
