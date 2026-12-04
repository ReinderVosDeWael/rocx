use rocx_layout::LayoutSession;

#[test]
fn baseline_and_malformed_tiff_stay_guarded_until_paint_is_supported() {
    let mut layout =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for bytes in [
        include_bytes!("fixtures/physical-inline-tiff.docx").as_slice(),
        include_bytes!("fixtures/physical-inline-tiff-truncated.docx").as_slice(),
    ] {
        assert_eq!(
            layout.open_sized_section_pages(bytes).err().as_deref(),
            Some(
                "body block 1: embedded image requires image/png, image/jpeg, image/gif or image/bmp content type"
            )
        );
    }
    let wrong_mime = include_bytes!("fixtures/physical-inline-tiff-wrong-mime.docx");
    assert_eq!(
        layout.open_sized_section_pages(wrong_mime).err().as_deref(),
        Some("body block 1: expected a PNG signature and IHDR chunk")
    );
}
