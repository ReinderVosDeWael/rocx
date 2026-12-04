use rocx_layout::{Affinity, LayoutSession, StoryKind, TextPoint};

#[test]
fn default_header_links_are_resolved_only_against_the_selected_story_owner() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let plain = session
        .open_sized_section_pages(include_bytes!("fixtures/physical-header-links-plain.docx"))
        .unwrap();
    let g = plain.geometry();
    assert_eq!(g.rows.len(), 3);
    for (page, expected) in ["word/header1.xml", "word/header1.xml", "word/header2.xml"]
        .into_iter()
        .enumerate()
    {
        let header = g.page_story(page, StoryKind::Header).unwrap();
        assert_eq!(header.part_name.as_ref(), expected);
        assert_eq!(g.hit_test(page, header.rows[0].x, header.rows[0].top), None);
        assert!(g.page_links(page).unwrap().is_empty());
    }
    for (bytes, last_target) in [
        (
            include_bytes!("fixtures/physical-header-links-local.docx").as_slice(),
            "https://example.invalid/local-header",
        ),
        (
            include_bytes!("fixtures/physical-header-links-inherited.docx").as_slice(),
            "https://example.invalid/first-header",
        ),
    ] {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let linked = opened.geometry();
        assert_eq!(linked.rows, g.rows);
        for (page, target) in [
            "https://example.invalid/first-header",
            "https://example.invalid/first-header",
            last_target,
        ]
        .into_iter()
        .enumerate()
        {
            let header = linked.page_story(page, StoryKind::Header).unwrap();
            assert_eq!(
                header.rows,
                g.page_story(page, StoryKind::Header).unwrap().rows
            );
            assert!(!header.links.is_empty());
            for region in header.links.iter() {
                assert_eq!((region.paragraph, region.start, region.end), (0, 0, 11));
                assert_eq!(region.target.as_ref(), target);
                assert!(region.left < region.right);
                assert_eq!(region.top, header.rows[region.row].top);
                assert_eq!(linked.hit_test(page, region.left, region.top), None);
            }
            assert!(linked.page_links(page).unwrap().is_empty());
        }
        let caret = linked
            .caret_box(
                TextPoint {
                    paragraph: 7,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let edited = opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        let reopened = session.open_sized_section_pages(&edited).unwrap();
        for page in 0..3 {
            assert_eq!(
                reopened
                    .geometry()
                    .page_story(page, StoryKind::Header)
                    .unwrap()
                    .links,
                linked.page_story(page, StoryKind::Header).unwrap().links
            );
        }
    }
    let error = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-header-links-non-http.docx"
        ))
        .err()
        .unwrap();
    assert!(
        error.contains("word/header2.xml") && error.contains("absolute HTTP(S) target"),
        "{error}"
    );
}
