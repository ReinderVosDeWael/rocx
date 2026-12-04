use rocx_layout::{LayoutSession, StoryKind};

#[test]
fn locally_owned_header_link_controls_preserve_plain_header_slots_while_guarded() {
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
    for bytes in [
        include_bytes!("fixtures/physical-header-links-local.docx").as_slice(),
        include_bytes!("fixtures/physical-header-links-inherited.docx").as_slice(),
    ] {
        let error = session.open_sized_section_pages(bytes).err().unwrap();
        assert!(
            error.contains("word/header1.xml") && error.contains("unsupported w:hyperlink"),
            "{error}"
        );
    }
}
