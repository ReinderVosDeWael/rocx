use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn picture_only_link_adds_destination_metadata_but_no_body_region() {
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
    let linked = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-hyperlink-picture-linked.docx"
        ))
        .unwrap();
    let lg = linked.geometry();
    let mut expected = image.clone();
    expected.link_target = Some("https://example.invalid/picture".into());
    assert_eq!(lg.page_images(1).unwrap(), std::slice::from_ref(&expected));
    assert_eq!(lg.rows, g.rows);
    assert_eq!(lg.layout.reuse.page_hits, g.rows.len());
    assert!(lg.page_links(1).unwrap().is_empty());
    assert_eq!(lg.hit_test(1, image.x + 10, image.top + 10), None);
    assert_eq!(
        lg.image_bytes(&image.part_name),
        g.image_bytes(&image.part_name)
    );
    let caret = lg
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let preview = linked
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&preview).unwrap();
    assert_eq!(reopened.geometry().page_images(1), lg.page_images(1));
    for (source, reason) in [
        (
            include_bytes!("fixtures/physical-hyperlink-picture-mixed.docx").as_slice(),
            "picture hyperlinks require exactly one drawing run",
        ),
        (
            include_bytes!("fixtures/physical-hyperlink-picture-non-http.docx").as_slice(),
            "must be an external hyperlink with an absolute HTTP(S) target",
        ),
    ] {
        assert!(
            session
                .open_sized_section_pages(source)
                .err()
                .unwrap()
                .contains(reason)
        );
    }
}
