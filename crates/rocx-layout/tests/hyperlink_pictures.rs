use rocx_layout::LayoutSession;

#[test]
fn picture_only_link_has_a_plain_control_and_mixed_content_stays_guarded() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let control = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-hyperlink-picture-plain.docx"
        ))
        .unwrap();
    let g = control.geometry();
    let [image] = g.page_images(1).unwrap() else {
        panic!("expected picture-only paragraph on the second sheet");
    };
    assert_eq!(
        (image.body_index, image.width, image.height),
        (1, 40 * 64, 34 * 64)
    );
    assert_eq!(g.hit_test(1, image.x + 10, image.top + 10), None);
    assert!(g.page_links(1).unwrap().is_empty());
    for source in [
        include_bytes!("fixtures/physical-hyperlink-picture-linked.docx").as_slice(),
        include_bytes!("fixtures/physical-hyperlink-picture-mixed.docx").as_slice(),
    ] {
        assert_eq!(
            session.open_sized_section_pages(source).err().as_deref(),
            Some("body block 1: inline 0: w:hyperlink only supports direct text runs")
        );
    }
}
