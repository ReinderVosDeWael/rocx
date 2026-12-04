use rocx_layout::LayoutSession;

#[test]
fn explicit_source_rectangles_stay_guarded_until_crop_paint_is_qualified() {
    let mut engine =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for input in [
        include_bytes!("fixtures/physical-inline-crop.docx").as_slice(),
        include_bytes!("fixtures/physical-inline-crop-empty.docx").as_slice(),
    ] {
        assert_eq!(
            engine.open_sized_section_pages(input).err().as_deref(),
            Some("body block 1: expected exactly 2 children in pic:blipFill")
        );
    }
}
