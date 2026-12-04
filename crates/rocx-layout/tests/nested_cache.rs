use rocx_layout::{Affinity, LayoutSession, TextPoint};

const NESTED: &[u8] = include_bytes!("fixtures/physical-nested-cache-nested.docx");

#[test]
fn clean_locked_nested_cache_matches_literal_color_and_caret_without_evaluation() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let plain = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-nested-cache-literal.docx"
        ))
        .unwrap();
    let nested = session.open_sized_section_pages(NESTED).unwrap();
    let g = nested.geometry();
    let control = plain.geometry();
    assert_eq!(g.rows, control.rows);
    assert_eq!(g.layout.paragraphs, control.layout.paragraphs);
    assert_eq!(g.page_glyph_colors(0), control.page_glyph_colors(0));
    assert_eq!(g.page_glyph_colors(0).unwrap()[0].rgb, [32, 80, 176]);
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
        nested
            .preview_replace(a, b, "Now")
            .unwrap_err()
            .contains("simple field paragraphs are read-only")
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
    let preview = nested
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let after = session.open_sized_section_pages(&preview).unwrap();
    assert_eq!(
        after.geometry().page_glyph_colors(0),
        g.page_glyph_colors(0)
    );
}

#[test]
fn dirty_unlocked_deeper_and_unsupported_instructions_do_not_use_the_saved_cache() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for (input, reason) in [
        (
            include_bytes!("fixtures/physical-nested-cache-dirty.docx").as_slice(),
            "clean stored result",
        ),
        (
            include_bytes!("fixtures/physical-nested-cache-unlocked.docx").as_slice(),
            "explicitly locked cache",
        ),
        (
            include_bytes!("fixtures/physical-nested-cache-toc.docx").as_slice(),
            "requires a bare DATE",
        ),
        (
            include_bytes!("fixtures/physical-nested-cache-raw.docx").as_slice(),
            "requires a bare DATE",
        ),
        (
            include_bytes!("fixtures/physical-nested-cache-deep.docx").as_slice(),
            "ordinary unformatted stored text",
        ),
    ] {
        let error = session.open_sized_section_pages(input).err().unwrap();
        assert!(error.contains(reason), "{error}");
    }
}
