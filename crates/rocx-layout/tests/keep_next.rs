use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint};

const INPUT: &[u8] = include_bytes!("fixtures/physical-keep-next.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

fn placement(snapshot: &PhysicalSnapshot) -> Vec<Vec<usize>> {
    snapshot
        .rows
        .iter()
        .map(|rows| rows.iter().map(|row| row.paragraph).collect())
        .collect()
}

#[test]
fn keep_next_moves_the_fitting_chain_and_preserves_later_page_caret() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let direct = session.open_pages(INPUT).unwrap();
    let sized = session.open_sized_pages(INPUT).unwrap();
    let sectioned = session.open_sized_section_pages(INPUT).unwrap();
    let snapshot = sized.geometry();
    assert_eq!(placement(snapshot), [vec![0, 1], vec![2, 3]]);
    assert_eq!(snapshot.rows, direct.geometry().rows);
    assert_eq!(snapshot.rows, sectioned.geometry().rows);
    let caret = snapshot
        .caret_box(
            TextPoint {
                paragraph: 3,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(caret.page, 1);
    assert_eq!(
        snapshot.hit_test(caret.page, caret.x, caret.top),
        Some((3, 2))
    );
}

#[test]
fn shrinking_a_linked_tail_on_a_later_sheet_invalidates_the_preceding_sheet() {
    let mut source = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = source.open_sized_pages(INPUT).unwrap();
    let oversized = before
        .preview_replace(
            TextPoint {
                paragraph: 3,
                offset: 0,
            },
            TextPoint {
                paragraph: 3,
                offset: 4,
            },
            "Alpha Delta Alpha Delta",
        )
        .unwrap();
    let mut warm = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let oversized = warm.open_sized_pages(&oversized).unwrap();
    assert_eq!(placement(oversized.geometry())[0], [0, 1, 2]);
    assert_eq!(oversized.geometry().rows[1][0].paragraph, 3);
    let shortened = warm.open_sized_pages(INPUT).unwrap();
    assert_eq!(shortened.geometry().layout.reuse.line_hits, 3);
    assert_eq!(shortened.geometry().layout.reuse.page_hits, 0);
    assert_eq!(shortened.geometry().rows, before.geometry().rows);
    let hot = warm.open_sized_pages(INPUT).unwrap();
    assert_eq!(hot.geometry().layout.reuse.page_hits, 2);
    assert_eq!(shortened.geometry().rows, hot.geometry().rows);
}

#[test]
fn draft_edit_and_cancel_recompute_the_chain_without_reopening() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut draft = session.open_sized_working_pages(INPUT, 3).unwrap();
    let original = draft.geometry().clone();
    let position = |offset| {
        original
            .visual_position(
                TextPoint {
                    paragraph: 3,
                    offset,
                },
                Affinity::Downstream,
                None,
            )
            .unwrap()
    };
    draft
        .apply(
            &mut session,
            &position(0),
            &position(4),
            "Alpha Delta Alpha Delta",
        )
        .unwrap();
    let oversized = draft.geometry().clone();
    assert_eq!(placement(&oversized)[0], [0, 1, 2]);
    draft.cancel(&mut session, &oversized).unwrap();
    assert_eq!(draft.geometry().rows, original.rows);
    assert_eq!(draft.export_docx(draft.geometry()).unwrap(), INPUT);
}
