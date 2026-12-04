use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn rotation_keeps_the_square_extent_body_hits_and_original_media() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let zero = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-inline-rotation-zero.docx"
        ))
        .unwrap();
    let base = &zero.geometry().page_images(1).unwrap()[0];
    assert_eq!(base.rotation_degrees, Some(0));
    assert_eq!(base.width, base.height);
    for (bytes, degrees) in [
        (
            include_bytes!("fixtures/physical-inline-rotation-quarter.docx").as_slice(),
            90,
        ),
        (
            include_bytes!("fixtures/physical-inline-rotation-half.docx").as_slice(),
            180,
        ),
        (
            include_bytes!("fixtures/physical-inline-rotation-three-quarter.docx").as_slice(),
            270,
        ),
    ] {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        let mut expected = base.clone();
        expected.rotation_degrees = Some(degrees);
        assert_eq!(g.page_images(1).unwrap(), [expected]);
        assert_eq!(g.rows, zero.geometry().rows);
        assert_eq!(g.layout.reuse.page_hits, g.rows.len());
        assert_eq!(g.hit_test(1, base.x + 1, base.top + 1), None);
        assert_eq!(
            g.image_bytes(&base.part_name),
            zero.geometry().image_bytes(&base.part_name)
        );
        let neighbor = g
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let preview = opened
            .preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
            .unwrap();
        let fresh = LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768)
            .unwrap()
            .open_sized_section_pages(&preview)
            .unwrap();
        assert_eq!(fresh.geometry().page_images(1), g.page_images(1));
        assert_eq!(
            fresh.geometry().image_bytes(&base.part_name),
            g.image_bytes(&base.part_name)
        );
    }
    for (bytes, reason) in [
        (
            include_bytes!("fixtures/physical-inline-rotation-diagonal.docx").as_slice(),
            "picture rotation requires a direct right angle from 0 to 270 degrees",
        ),
        (
            include_bytes!("fixtures/physical-inline-rotation-non-square.docx").as_slice(),
            "picture rotation requires a square extent",
        ),
        (
            include_bytes!("fixtures/physical-inline-rotation-with-crop.docx").as_slice(),
            "combined picture rotation and crop or flip are unsupported",
        ),
        (
            include_bytes!("fixtures/physical-inline-rotation-with-flip.docx").as_slice(),
            "combined picture rotation and crop or flip are unsupported",
        ),
    ] {
        assert_eq!(
            session.open_sized_section_pages(bytes).err().unwrap(),
            format!("body block 1: {reason}")
        );
    }
}
