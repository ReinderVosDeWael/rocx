use rocx_layout::LayoutSession;

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ELLIPSE: &[u8] = include_bytes!("fixtures/physical-inline-ellipse.docx");
const PNG_CONTROL: &[u8] = include_bytes!("fixtures/physical-inline-png.docx");

#[test]
fn measured_ellipse_is_not_published_as_an_empty_or_image_row() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(PNG_CONTROL).unwrap();
    assert!(session.open_sized_pages(ELLIPSE).is_err());
    assert_eq!(
        session
            .open_sized_section_pages(ELLIPSE)
            .err()
            .expect("measurement is not paint"),
        "body block 1: inline ellipse paint is not implemented (2560 × 1536 layout units, #209050)"
    );
    let after = session.open_sized_section_pages(PNG_CONTROL).unwrap();
    assert_eq!(before.geometry().rows, after.geometry().rows);
    assert_eq!(
        before.geometry().page_images(1),
        after.geometry().page_images(1)
    );
    assert_eq!(
        after.geometry().layout.reuse.page_hits,
        after.geometry().rows.len()
    );
}
