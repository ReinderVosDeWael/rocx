use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, StoryKind, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const LINKED: &[u8] = include_bytes!("fixtures/physical-variant-story-links-linked.docx");

#[test]
fn variants_resolve_each_selected_part_without_turning_links_into_body_hits() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let plain = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-variant-story-links-plain.docx"
        ))
        .unwrap();
    let linked = session.open_sized_section_pages(LINKED).unwrap();
    let g = linked.geometry();
    assert_eq!(g.rows, plain.geometry().rows);
    assert_eq!(g.rows.len(), 4);
    for (page, slot) in ["first", "even", "default", "first"]
        .into_iter()
        .enumerate()
    {
        assert!(g.page_links(page).unwrap().is_empty());
        for (role, kind) in [("header", StoryKind::Header), ("footer", StoryKind::Footer)] {
            let story = g.page_story(page, kind).unwrap();
            let control = plain.geometry().page_story(page, kind).unwrap();
            assert_eq!(story.rows, control.rows);
            assert_eq!(story.part_name, control.part_name);
            assert!(control.links.is_empty());
            if slot == "default" {
                assert!(story.links.is_empty());
                continue;
            }
            let local = page == 3 && role == "header";
            assert_eq!(story.inherited, page == 3 && !local);
            assert_target(
                g,
                page,
                kind,
                &format!("{}-{slot}-{role}", usize::from(local)),
            );
        }
    }

    let point = TextPoint {
        paragraph: 5,
        offset: 5,
    };
    let caret = g.caret_box(point, Affinity::Upstream).unwrap();
    let preview = linked
        .preview_insert(caret.page, caret.x, caret.top, &" Alpha".repeat(24))
        .unwrap();
    let edited = session.open_sized_section_pages(&preview).unwrap();
    let new = edited.geometry();
    let first_later = (0..new.rows.len())
        .find(|&page| new.page_metrics(page).unwrap().section == 1)
        .unwrap();
    assert!(first_later > 3);
    assert_target(new, first_later, StoryKind::Header, "1-first-header");
    assert_target(new, first_later, StoryKind::Footer, "0-first-footer");
    let cold = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(&preview)
        .unwrap();
    assert_eq!(new.rows, cold.geometry().rows);
    for page in 0..new.rows.len() {
        for kind in [StoryKind::Header, StoryKind::Footer] {
            assert_eq!(
                new.page_story(page, kind).unwrap().links,
                cold.geometry().page_story(page, kind).unwrap().links
            );
        }
    }

    let bad = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-variant-story-links-non-http.docx"
        ))
        .err()
        .unwrap();
    assert!(
        bad.contains("word/footer3.xml") && bad.contains("absolute HTTP(S) target"),
        "{bad}"
    );
}

fn assert_target(g: &PhysicalSnapshot, page: usize, kind: StoryKind, expected: &str) {
    let story = g.page_story(page, kind).unwrap();
    assert!(!story.links.is_empty());
    for region in story.links.iter() {
        assert_eq!(
            region.target.as_ref(),
            format!("https://example.invalid/{expected}")
        );
        assert_eq!(region.top, story.rows[region.row].top);
        assert!(g.hit_test(page, region.left, region.top).is_none());
    }
}
