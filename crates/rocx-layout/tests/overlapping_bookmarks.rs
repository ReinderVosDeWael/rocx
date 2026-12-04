use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn links_resolve_overlapping_and_nested_ranges_in_start_marker_order() {
    for (source, endpoints) in [
        (
            include_bytes!("fixtures/physical-bookmarks-overlap.docx").as_slice(),
            [(1, 3), (2, 4)],
        ),
        (
            include_bytes!("fixtures/physical-bookmarks-nested.docx").as_slice(),
            [(1, 4), (2, 3)],
        ),
    ] {
        let mut session =
            LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768)
                .unwrap();
        let plain = session
            .open_sized_section_pages(include_bytes!("fixtures/physical-bookmarks-plain.docx"))
            .unwrap();
        let bound = session.open_sized_section_pages(source).unwrap();
        let g = bound.geometry();
        assert_eq!(g.rows, plain.geometry().rows);
        assert_eq!(g.layout.reuse.page_hits, g.rows.len());
        assert_eq!(
            g.bookmarks()
                .iter()
                .map(|range| (range.name.as_str(), range.paragraph, range.start, range.end))
                .collect::<Vec<_>>(),
            [
                ("First", 1, endpoints[0].0, endpoints[0].1),
                ("Second", 1, endpoints[1].0, endpoints[1].1)
            ]
        );
        let [first, second] = g.bookmark_links() else {
            panic!("expected two destinations")
        };
        assert_eq!((first.paragraph, first.start, first.end), (0, 0, 3));
        assert_eq!((second.paragraph, second.start, second.end), (0, 4, 7));
        assert_eq!(&first.target, &g.bookmarks()[0]);
        assert_eq!(&second.target, &g.bookmarks()[1]);
        let carets = |paragraph, offset| {
            g.caret_box(TextPoint { paragraph, offset }, Affinity::Downstream)
                .unwrap()
        };
        let target = carets(1, 2);
        assert!(
            bound
                .preview_insert(target.page, target.x, target.top, "!")
                .is_err()
        );
        let neighbor = carets(2, 2);
        let preview = bound
            .preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
            .unwrap();
        let next = session.open_sized_section_pages(&preview).unwrap();
        assert_eq!(next.geometry().bookmarks(), g.bookmarks());
        assert_eq!(next.geometry().bookmark_links(), g.bookmark_links());
    }
}
