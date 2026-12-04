use rocx::editor::{BodyBlock, ImportedDocument, LayoutEdit, LayoutField, LayoutTab, LayoutValue};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ORIGINAL: &[u8] = include_bytes!("fixtures/physical-direct-left-tabs.docx");
const ALTERNATE: &[u8] = include_bytes!("fixtures/physical-direct-left-tabs-alt.docx");

#[test]
fn stop_change_reuses_shapes_but_not_the_tabbed_rows_or_placed_page() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let original = session.open_sized_section_pages(ORIGINAL).unwrap();
    let alternate = session.open_sized_section_pages(ALTERNATE).unwrap();
    let geometry = original.geometry();
    let revised = alternate.geometry();
    assert_eq!(revised.layout.reuse.shaped_hits, 2);
    assert_eq!(revised.layout.reuse.line_hits, 1);
    assert_eq!(revised.layout.reuse.page_hits, 0);
    assert_eq!(geometry.rows.len(), 1);
    let expected = [(1, 2), (5, 6)];
    for (row, (start, end)) in expected.into_iter().enumerate() {
        let line = &geometry.layout.paragraphs[0][row];
        assert_eq!(line.glyphs.len(), 2);
        assert!(line.glyphs.iter().all(|glyph| glyph.cluster != start));
        let a = TextPoint {
            paragraph: 0,
            offset: start,
        };
        let b = TextPoint {
            paragraph: 0,
            offset: end,
        };
        let caret = |offset| geometry.caret_box(offset, Affinity::Downstream).unwrap();
        let rect = geometry.selection_rects(a, b).unwrap()[0];
        assert_eq!((rect.left, rect.right), (caret(a).x, 640 + 1280));
        assert_eq!(
            geometry.hit_test(0, rect.right - 1, rect.top),
            Some((0, end))
        );
        let after = revised.caret_box(b, Affinity::Downstream).unwrap();
        assert_eq!(after.x, 640 + 1600);
    }
    assert!(session.layout(&["A\tB".into()], 4000, 8).is_err());
    assert!(session.open_sized_pages(ORIGINAL).is_err());
    let reopened = session.open_sized_section_pages(ORIGINAL).unwrap();
    assert_eq!(reopened.geometry().layout.reuse.line_hits, 2);
}

#[test]
fn unsupported_fallback_and_wrapping_are_refused_without_losing_previous_wrap() {
    let input = ImportedDocument::open(ORIGINAL).unwrap();
    let BodyBlock::Paragraph(paragraph) = &input.body()[0] else {
        unreachable!()
    };
    let change = |positions: &[i32]| {
        let tabs = (!positions.is_empty()).then(|| {
            LayoutValue::Tabs(
                positions
                    .iter()
                    .map(|&position| LayoutTab {
                        position,
                        alignment: "left".into(),
                        leader: None,
                    })
                    .collect(),
            )
        });
        input
            .preview_layout(&[LayoutEdit::Paragraph(
                paragraph.anchor.clone(),
                LayoutField::TabStops,
                tabs,
            )])
            .unwrap()
            .to_docx()
            .unwrap()
    };
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    session.open_sized_section_pages(ORIGINAL).unwrap();
    for (positions, message) in [
        (
            &[][..],
            "default tabs require ordinary direct text and tab runs",
        ),
        (&[1][..], "no explicit tab stop"),
        (&[1199][..], "would require soft wrapping"),
        (&[1201][..], "exceeds the text width"),
    ] {
        let error = session
            .open_sized_section_pages(&change(positions))
            .err()
            .unwrap();
        assert!(error.contains(message), "{error}");
    }
    let reopened = session.open_sized_section_pages(ORIGINAL).unwrap();
    assert_eq!(reopened.geometry().layout.reuse.line_hits, 2);
    assert_eq!(reopened.geometry().layout.reuse.page_hits, 1);
}
