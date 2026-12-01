use std::sync::Arc;

use rocx_layout::{Affinity, LayoutSession, TextPoint};

const SOURCE: &[u8] = include_bytes!("fixtures/physical-direct-run-colors.docx");
const ALTERNATE: &[u8] = include_bytes!("fixtures/physical-direct-run-colors-alternate.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn recolor_reuses_wrapping_pages_and_scalar_hits() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(SOURCE).is_err());
    let first = session.open_sized_section_pages(SOURCE).unwrap();
    let revision = session.open_sized_section_pages(ALTERNATE).unwrap();
    let (a, b) = (first.geometry(), revision.geometry());
    assert_eq!(b.layout.reuse.line_hits, 2);
    assert_eq!(b.layout.reuse.page_hits, a.rows.len());
    assert_eq!(a.rows, b.rows);
    assert!(Arc::ptr_eq(&a.rows[0], &b.rows[0]));
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    let before = a.page_glyph_colors(0).unwrap();
    let after = b.page_glyph_colors(0).unwrap();
    assert_eq!(
        before.iter().map(|span| span.rgb).collect::<Vec<_>>(),
        [[192, 32, 48], [32, 80, 176]]
    );
    assert_eq!(
        after.iter().map(|span| span.rgb).collect::<Vec<_>>(),
        [[160, 48, 80], [48, 112, 192]]
    );
    for (original, updated) in before.iter().zip(after) {
        assert_eq!(
            (original.row, original.start, original.end),
            (updated.row, updated.start, updated.end)
        );
    }
    assert!(b.page_glyph_colors(b.rows.len()).is_none());
    let point = TextPoint {
        paragraph: 1,
        offset: 2,
    };
    let caret = a.caret_box(point, Affinity::Downstream).unwrap();
    assert_eq!(b.hit_test(caret.page, caret.x, caret.top), Some((1, 2)));
    let preview = first
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let revised = session.open_sized_section_pages(&preview).unwrap();
    assert_eq!(
        a.page_glyph_colors(0),
        revised.geometry().page_glyph_colors(0)
    );
}
