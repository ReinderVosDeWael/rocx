use rocx_layout::LayoutSession;

#[test]
fn single_face_sectioned_flow_rejects_both_direct_weights_with_or_without_revision() {
    let font = include_bytes!("fonts/DejaVuSans-subset.ttf");
    let mut layout = LayoutSession::new(font.to_vec(), 768).unwrap();
    for bytes in [
        include_bytes!("fixtures/physical-format-revision-regular-tracked.docx").as_slice(),
        include_bytes!("fixtures/physical-format-revision-regular-control.docx").as_slice(),
        include_bytes!("fixtures/physical-format-revision-bold-tracked.docx").as_slice(),
        include_bytes!("fixtures/physical-format-revision-bold-control.docx").as_slice(),
    ] {
        assert_eq!(
            layout.open_sized_section_pages(bytes).err().as_deref(),
            Some("body block 1: run 1: unsupported w:b")
        );
    }
}
