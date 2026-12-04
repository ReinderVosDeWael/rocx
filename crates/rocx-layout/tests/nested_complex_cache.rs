use rocx_layout::{Affinity, LayoutSession, TextPoint};

const NESTED: &[u8] = include_bytes!("fixtures/physical-nested-complex-cache-nested.docx");

#[test]
fn nested_complex_cache_has_only_saved_text_carets_and_color() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let plain = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-nested-complex-cache-literal.docx"
        ))
        .unwrap();
    let opened = session.open_sized_section_pages(NESTED).unwrap();
    let g = opened.geometry();
    let control = plain.geometry();
    assert_eq!(g.rows, control.rows);
    assert_eq!(g.layout.paragraphs, control.layout.paragraphs);
    assert_eq!(g.page_glyph_colors(0), control.page_glyph_colors(0));
    assert_eq!(g.page_glyph_colors(0).unwrap()[0].rgb, [192, 32, 48]);
    let a = TextPoint {
        paragraph: 0,
        offset: 2,
    };
    let b = TextPoint {
        paragraph: 0,
        offset: 6,
    };
    assert_eq!(g.selection_rects(a, b), control.selection_rects(a, b));
    assert!(
        opened
            .preview_replace(a, b, "Now")
            .unwrap_err()
            .contains("complex field paragraphs are read-only")
    );
    assert!(
        g.caret_box(
            TextPoint {
                paragraph: 0,
                offset: 9
            },
            Affinity::Downstream
        )
        .is_none()
    );
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let preview = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let edited = session.open_sized_section_pages(&preview).unwrap();
    assert_eq!(
        edited.geometry().page_glyph_colors(0),
        g.page_glyph_colors(0)
    );
}

#[test]
fn nested_complex_cache_requires_clean_locks_and_balanced_markers() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for (input, reason) in [
        (
            include_bytes!("fixtures/physical-nested-complex-cache-dirty.docx").as_slice(),
            "clean stored result",
        ),
        (
            include_bytes!("fixtures/physical-nested-complex-cache-unlocked.docx").as_slice(),
            "explicitly locked cache",
        ),
        (
            include_bytes!("fixtures/physical-nested-complex-cache-missing-inner-end.docx")
                .as_slice(),
            "incomplete complex field",
        ),
    ] {
        let error = session.open_sized_section_pages(input).err().unwrap();
        assert!(error.contains(reason), "{error}");
    }
}
