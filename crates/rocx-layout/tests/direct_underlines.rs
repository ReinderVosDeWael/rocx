use std::sync::Arc;

use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const DECORATED: &[u8] = include_bytes!("fixtures/physical-direct-underlines.docx");
const PLAIN: &[u8] = include_bytes!("fixtures/physical-direct-underlines-plain.docx");

#[test]
fn underlines_follow_wraps_and_run_color_without_replacing_geometry() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(PLAIN).unwrap();
    let after = session.open_sized_section_pages(DECORATED).unwrap();
    let geometry = after.geometry();
    assert_eq!(geometry.layout.reuse.line_hits, 2);
    assert_eq!(geometry.layout.reuse.page_hits, 2);
    assert!(Arc::ptr_eq(&geometry.rows[0], &before.geometry().rows[0]));
    let segments = geometry.page_underlines(0).unwrap();
    assert_eq!(
        segments
            .iter()
            .map(|s| (s.start, s.end, s.rgb))
            .collect::<Vec<_>>(),
        [
            (0, 4, None),
            (4, 10, Some([37, 60, 153])),
            (10, 15, Some([37, 60, 153]))
        ]
    );
    assert!(
        segments
            .iter()
            .all(|segment| segment.thickness > 0 && segment.left < segment.right)
    );
    assert!(before.geometry().page_underlines(0).unwrap().is_empty());
    assert!(geometry.page_underlines(1).unwrap().is_empty());
    assert!(geometry.page_underlines(2).is_none());
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = after
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(reopened.geometry().page_underlines(0).unwrap(), segments);
    assert!(session.open_sized_pages(DECORATED).is_err());
}
