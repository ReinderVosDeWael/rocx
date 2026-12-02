use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const RIGHT: &[u8] = include_bytes!("fixtures/physical-tab-decimal-witness.docx");
const DECIMAL: &[u8] = include_bytes!("fixtures/physical-tab-decimal-witness-decimal.docx");
const COMMA: &[u8] = include_bytes!("fixtures/physical-tab-decimal-witness-comma.docx");
const INVALID: &[u8] = include_bytes!("fixtures/physical-tab-decimal-witness-invalid-field.docx");

fn session() -> LayoutSession {
    LayoutSession::new(FONT.to_vec(), 768).unwrap()
}

#[test]
fn decimal_aligns_the_period_without_changing_glyphs_or_source_stops() {
    let mut cached = session();
    let right = cached.open_sized_section_pages(RIGHT).unwrap();
    let decimal = cached.open_sized_section_pages(DECIMAL).unwrap();
    let cold = session().open_sized_section_pages(DECIMAL).unwrap();
    let geometry = decimal.geometry();
    assert_eq!(
        geometry.layout.paragraphs,
        cold.geometry().layout.paragraphs
    );
    assert_eq!(geometry.rows, cold.geometry().rows);
    assert_eq!(geometry.rows.len(), 1);
    let reuse = &geometry.layout.reuse;
    assert_eq!(
        (reuse.shaped_hits, reuse.line_hits, reuse.page_hits),
        (2, 1, 0)
    );

    let point = |offset| TextPoint {
        paragraph: 0,
        offset,
    };
    let caret = |offset| {
        geometry
            .caret_box(point(offset), Affinity::Downstream)
            .unwrap()
    };
    for (row, (tab, separator)) in [(1, 4), (8, 10)].into_iter().enumerate() {
        let aligned = &geometry.layout.paragraphs[0][row];
        let control = &right.geometry().layout.paragraphs[0][row];
        assert_eq!(aligned.start, control.start);
        assert_eq!(aligned.end, control.end);
        assert_eq!(
            aligned.carets.iter().map(|c| c.offset).collect::<Vec<_>>(),
            control.carets.iter().map(|c| c.offset).collect::<Vec<_>>()
        );
        assert_eq!(aligned.glyphs.len(), 5);
        assert_eq!(aligned.glyphs.len(), control.glyphs.len());
        let field_shift = aligned.glyphs[1].x - control.glyphs[1].x;
        for (a, b) in aligned.glyphs.iter().zip(&control.glyphs) {
            assert_eq!(
                (a.id, a.cluster, a.y, a.font_size),
                (b.id, b.cluster, b.y, b.font_size)
            );
            assert_ne!(a.cluster, tab, "tabs do not paint glyphs");
            // Design advances are identical; position-dependent rounding
            // of the placed endpoints can shift an advance by one unit.
            assert!((a.advance - b.advance).abs() <= 1);
            if a.cluster > tab {
                assert!((a.x - b.x - field_shift).abs() <= 1);
            }
        }
        assert_eq!(aligned.glyphs[0].x, control.glyphs[0].x);
        let anchor = caret(separator);
        assert_eq!(anchor.x, 640 + 2560);
        assert_eq!(
            geometry.hit_test(anchor.page, anchor.x, anchor.top),
            Some((0, separator))
        );
        assert_eq!(control.width, 2560);
        assert!(aligned.width > control.width);
        let rect = geometry
            .selection_rects(point(tab), point(tab + 1))
            .unwrap()[0];
        assert_eq!((rect.left, rect.right), (caret(tab).x, caret(tab + 1).x));
        assert!(rect.right - rect.left > 2);
        assert_eq!(
            geometry.hit_test(anchor.page, rect.left + 1, rect.top),
            Some((0, tab))
        );
        assert_eq!(
            geometry.hit_test(anchor.page, rect.right - 1, rect.top),
            Some((0, tab + 1))
        );
    }
    let first_field = caret(2);
    assert!(
        decimal
            .preview_insert(first_field.page, first_field.x, first_field.top, "!")
            .unwrap_err()
            .contains("range requires a plain direct body paragraph")
    );

    for (source, message) in [
        (
            COMMA,
            r#"decimal tabs require explicit w:decimalSymbol w:val=".""#,
        ),
        (
            INVALID,
            "decimal tab at scalar 1 requires a field of ASCII digits",
        ),
    ] {
        let error = cached.open_sized_section_pages(source).err().unwrap();
        assert!(error.contains(message), "{error}");
    }
    let reopened = cached.open_sized_section_pages(DECIMAL).unwrap();
    let reuse = &reopened.geometry().layout.reuse;
    assert_eq!(
        (reuse.shaped_hits, reuse.line_hits, reuse.page_hits),
        (2, 2, 1)
    );
    assert!(cached.open_sized_pages(DECIMAL).is_err());
}
