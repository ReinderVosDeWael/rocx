use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn locked_ref_paints_its_saved_words_without_resolving_the_bookmark() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let literal = session
        .open_sized_section_pages(include_bytes!("fixtures/physical-locked-ref-literal.docx"))
        .unwrap();
    for bytes in [
        include_bytes!("fixtures/physical-locked-ref-simple.docx").as_slice(),
        include_bytes!("fixtures/physical-locked-ref-complex.docx").as_slice(),
        include_bytes!("fixtures/physical-locked-ref-unresolved.docx").as_slice(),
    ] {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        assert_eq!(g.rows, literal.geometry().rows);
        assert_eq!(g.layout.reuse.page_hits, g.rows.len());
        assert_eq!(g.bookmarks(), literal.geometry().bookmarks());
        assert!(g.bookmark_links().is_empty());
        let caret = |paragraph, offset| {
            g.caret_box(TextPoint { paragraph, offset }, Affinity::Downstream)
                .unwrap()
        };
        let cached = caret(1, 5);
        assert!(
            opened
                .preview_insert(cached.page, cached.x, cached.top, "!")
                .unwrap_err()
                .contains("read-only")
        );
        let neighbor = caret(2, 2);
        let edited = opened
            .preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
            .unwrap();
        let cold = LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768)
            .unwrap()
            .open_sized_section_pages(&edited)
            .unwrap();
        assert_eq!(cold.geometry().bookmarks(), g.bookmarks());
    }
    for (bytes, diagnostic) in [
        (
            include_bytes!("fixtures/physical-locked-ref-unlocked.docx").as_slice(),
            "explicitly locked cache",
        ),
        (
            include_bytes!("fixtures/physical-locked-ref-dirty.docx").as_slice(),
            "clean stored result",
        ),
        (
            include_bytes!("fixtures/physical-locked-ref-switch.docx").as_slice(),
            "requires a bare",
        ),
    ] {
        assert!(
            session
                .open_sized_section_pages(bytes)
                .err()
                .unwrap()
                .contains(diagnostic)
        );
    }
}
