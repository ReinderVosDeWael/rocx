use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn cross_paragraph_destinations_preserve_source_ends_and_paint_geometry() {
    let mut engine =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let plain = engine
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-cross-bookmarks-plain.docx"
        ))
        .unwrap();
    let source = engine
        .open_sized_section_pages(include_bytes!("fixtures/physical-cross-bookmarks.docx"))
        .unwrap();
    let g = source.geometry();
    assert_eq!(g.rows, plain.geometry().rows);
    assert_eq!(g.layout.reuse.page_hits, g.rows.len());
    let endpoint = |paragraph, offset| {
        g.caret_box(TextPoint { paragraph, offset }, Affinity::Downstream)
            .unwrap()
    };
    assert_eq!((endpoint(1, 1).page, endpoint(2, 1).page), (1, 2));
    let ranges = g.bookmarks();
    assert_eq!(
        ranges
            .iter()
            .map(|r| (r.paragraph, r.start, r.end_paragraph, r.end))
            .collect::<Vec<_>>(),
        [(1, 1, Some(2), 1), (1, 2, Some(2), 2)]
    );
    assert_eq!(
        g.bookmark_links()
            .iter()
            .map(|l| &l.target)
            .collect::<Vec<_>>(),
        ranges.iter().collect::<Vec<_>>()
    );
    for range in ranges {
        let a = TextPoint {
            paragraph: range.paragraph,
            offset: range.start,
        };
        let b = TextPoint {
            paragraph: range.end_paragraph.unwrap(),
            offset: range.end,
        };
        assert_eq!(
            g.selection_rects(a, b)
                .unwrap()
                .iter()
                .map(|r| r.page)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        for point in [a, b] {
            let caret = endpoint(point.paragraph, point.offset);
            assert!(
                source
                    .preview_insert(caret.page, caret.x, caret.top, "!")
                    .unwrap_err()
                    .contains("read-only")
            );
        }
    }
    let neighbor = endpoint(3, 2);
    let preview = source
        .preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
        .unwrap();
    let reopened = engine.open_sized_section_pages(&preview).unwrap();
    assert_eq!(reopened.geometry().bookmark_links(), g.bookmark_links());
    assert_eq!(
        engine
            .open_sized_section_pages(include_bytes!(
                "fixtures/physical-cross-bookmarks-unmatched.docx"
            ))
            .err()
            .as_deref(),
        Some("body block 2 inline 3: bookmark start and end IDs differ")
    );
}
