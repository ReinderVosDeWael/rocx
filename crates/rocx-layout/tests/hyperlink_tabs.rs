use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn direct_link_tab_geometry_uses_the_same_explicit_left_stop_as_plain_text() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let base = session
        .open_sized_section_pages(include_bytes!("fixtures/physical-hyperlink-tab-plain.docx"))
        .unwrap();
    let linked = session
        .open_sized_section_pages(include_bytes!("fixtures/physical-hyperlink-tab-left.docx"))
        .unwrap();
    let g = linked.geometry();
    assert_eq!(g.rows, base.geometry().rows);
    assert_eq!(g.layout.reuse.page_hits, g.rows.len());
    let caret = |offset| {
        g.caret_box(
            TextPoint {
                paragraph: 0,
                offset,
            },
            Affinity::Downstream,
        )
        .unwrap()
    };
    let before = caret(4);
    let after = caret(5);
    assert!(before.x < after.x);
    assert_eq!((before.page, before.top), (after.page, after.top));
    let [region] = g.page_links(before.page).unwrap() else {
        panic!("expected one link region")
    };
    assert_eq!((region.paragraph, region.start, region.end), (0, 3, 6));
    assert_eq!(region.target.as_ref(), "https://example.invalid/tab");
    assert!(region.rect.left < before.x && after.x < region.rect.right);
    let middle = (before.x + after.x) / 2;
    assert!(matches!(
        g.hit_test(before.page, middle, before.top),
        Some((0, 4 | 5))
    ));
    assert!(
        linked
            .preview_insert(before.page, middle, before.top, "!")
            .unwrap_err()
            .contains("read-only")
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
    let edited = linked
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let after_edit = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(
        after_edit.geometry().page_links(before.page),
        g.page_links(before.page)
    );
    for bytes in [
        include_bytes!("fixtures/physical-hyperlink-tab-unset.docx").as_slice(),
        include_bytes!("fixtures/physical-hyperlink-tab-right.docx").as_slice(),
    ] {
        assert_eq!(
            session.open_sized_section_pages(bytes).err().as_deref(),
            Some("body block 0 inline 1: linked tab requires one explicit left stop")
        );
    }
}
