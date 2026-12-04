use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn direct_flip_keeps_picture_placement_and_package_media() {
    let fresh =
        || LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for (bytes, flags) in [
        (
            include_bytes!("fixtures/physical-inline-flip-horizontal.docx").as_slice(),
            (Some(true), None),
        ),
        (
            include_bytes!("fixtures/physical-inline-flip-vertical.docx").as_slice(),
            (None, Some(true)),
        ),
        (
            include_bytes!("fixtures/physical-inline-flip-off.docx").as_slice(),
            (Some(false), Some(false)),
        ),
    ] {
        let mut engine = fresh();
        let plain = engine
            .open_sized_section_pages(include_bytes!("fixtures/physical-inline-bmp.docx"))
            .unwrap();
        let opened = engine.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        let mut expected = plain.geometry().page_images(1).unwrap()[0].clone();
        (expected.flip_horizontal, expected.flip_vertical) = flags;
        assert_eq!(g.page_images(1).unwrap(), std::slice::from_ref(&expected));
        assert_eq!(g.rows, plain.geometry().rows);
        assert_eq!(g.layout.reuse.page_hits, 3);
        assert_eq!(
            g.image_bytes(&expected.part_name),
            plain.geometry().image_bytes(&expected.part_name)
        );
        assert_eq!(g.hit_test(1, expected.x + 10, expected.top + 10), None);
        let caret = g
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let preview = opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        let after = engine.open_sized_section_pages(&preview).unwrap();
        assert_eq!(after.geometry().page_images(1), g.page_images(1));
        assert_eq!(
            after.geometry().image_bytes(&expected.part_name),
            g.image_bytes(&expected.part_name)
        );
    }
    let combined = include_bytes!("fixtures/physical-inline-flip-with-crop.docx");
    assert_eq!(
        fresh().open_sized_section_pages(combined).err().as_deref(),
        Some("body block 1: combined picture crop and flip are unsupported")
    );
}
