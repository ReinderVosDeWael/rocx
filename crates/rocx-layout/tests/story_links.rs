use rocx_layout::{Affinity, LayoutSession, StoryKind, TextPoint};

#[test]
fn default_margin_links_are_resolved_only_against_the_selected_story_owner() {
    macro_rules! inputs {
        ($kind:literal) => {
            [
                include_bytes!(concat!("fixtures/physical-", $kind, "-links-plain.docx"))
                    .as_slice(),
                include_bytes!(concat!("fixtures/physical-", $kind, "-links-local.docx"))
                    .as_slice(),
                include_bytes!(concat!(
                    "fixtures/physical-",
                    $kind,
                    "-links-inherited.docx"
                ))
                .as_slice(),
                include_bytes!(concat!("fixtures/physical-", $kind, "-links-non-http.docx"))
                    .as_slice(),
            ]
        };
    }
    for (kind, documents) in [
        (StoryKind::Header, inputs!("header")),
        (StoryKind::Footer, inputs!("footer")),
    ] {
        check_owner(kind, documents);
    }
}

fn check_owner(kind: StoryKind, [plain, local, inherited, bad]: [&[u8]; 4]) {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let plain = session.open_sized_section_pages(plain).unwrap();
    let g = plain.geometry();
    assert_eq!(g.rows.len(), 3);
    let role = kind.as_str();
    for (page, part) in [1, 1, 2].into_iter().enumerate() {
        let story = g.page_story(page, kind).unwrap();
        assert_eq!(story.part_name.as_ref(), format!("word/{role}{part}.xml"));
        assert_eq!(g.hit_test(page, story.rows[0].x, story.rows[0].top), None);
        assert!(g.page_links(page).unwrap().is_empty());
    }
    for (bytes, last_target) in [(local, "local"), (inherited, "first")] {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let linked = opened.geometry();
        assert_eq!(linked.rows, g.rows);
        for (page, target) in ["first", "first", last_target].into_iter().enumerate() {
            let story = linked.page_story(page, kind).unwrap();
            assert_eq!(story.rows, g.page_story(page, kind).unwrap().rows);
            assert!(!story.links.is_empty());
            for region in story.links.iter() {
                assert_eq!((region.paragraph, region.start, region.end), (0, 0, 11));
                assert_eq!(
                    region.target.as_ref(),
                    format!("https://example.invalid/{target}-{role}")
                );
                assert!(region.left < region.right);
                assert_eq!(region.top, story.rows[region.row].top);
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
                reopened.geometry().page_story(page, kind).unwrap().links,
                linked.page_story(page, kind).unwrap().links
            );
        }
    }
    let error = session.open_sized_section_pages(bad).err().unwrap();
    assert!(
        error.contains(&format!("word/{role}2.xml")) && error.contains("absolute HTTP(S) target"),
        "{error}"
    );
}
