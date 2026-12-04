use rocx_layout::LayoutSession;

#[test]
fn inline_rotation_controls_reject_before_transform_geometry_is_enabled() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for bytes in [
        include_bytes!("fixtures/physical-inline-rotation-zero.docx").as_slice(),
        include_bytes!("fixtures/physical-inline-rotation-quarter.docx").as_slice(),
        include_bytes!("fixtures/physical-inline-rotation-half.docx").as_slice(),
        include_bytes!("fixtures/physical-inline-rotation-three-quarter.docx").as_slice(),
        include_bytes!("fixtures/physical-inline-rotation-diagonal.docx").as_slice(),
        include_bytes!("fixtures/physical-inline-rotation-non-square.docx").as_slice(),
    ] {
        assert_eq!(
            session.open_sized_section_pages(bytes).err().as_deref(),
            Some("body block 1: unsupported a:xfrm attribute rot")
        );
    }
}
