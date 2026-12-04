use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn linked_line_break_preserves_plain_geometry_and_spans_two_hit_regions() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let control = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-hyperlink-break-plain.docx"
        ))
        .unwrap();
    let snapshot = control.geometry();
    let caret = |offset| {
        snapshot
            .caret_box(
                TextPoint {
                    paragraph: 0,
                    offset,
                },
                Affinity::Downstream,
            )
            .unwrap()
    };
    assert_eq!(caret(4).page, caret(10).page);
    assert!(caret(4).top < caret(10).top);
    let opened = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-hyperlink-break-line.docx"
        ))
        .unwrap();
    let linked = opened.geometry();
    assert_eq!(linked.rows, snapshot.rows);
    assert_eq!(linked.layout.reuse.page_hits, linked.rows.len());
    let [first, second] = linked.page_links(caret(4).page).unwrap() else {
        panic!("expected a region for each line");
    };
    let a = TextPoint {
        paragraph: 0,
        offset: 4,
    };
    let b = TextPoint {
        paragraph: 0,
        offset: 15,
    };
    let rects = snapshot.selection_rects(a, b).unwrap();
    assert_eq!([first.rect, second.rect], rects.as_slice());
    for region in [first, second] {
        assert_eq!((region.paragraph, region.start, region.end), (0, 4, 15));
        assert_eq!(region.target.as_ref(), "https://example.invalid/line-break");
    }
    assert!(
        opened
            .preview_replace(a, b, "X")
            .unwrap_err()
            .contains("read-only")
    );
    let caret = linked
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
    let next = session.open_sized_section_pages(&preview).unwrap();
    assert_eq!(
        next.geometry().page_links(first.rect.page),
        linked.page_links(first.rect.page)
    );
    assert!(
        session
            .open_sized_section_pages(include_bytes!(
                "fixtures/physical-hyperlink-break-page.docx"
            ))
            .err()
            .unwrap()
            .contains("permits one standalone ordinary line break")
    );
}
