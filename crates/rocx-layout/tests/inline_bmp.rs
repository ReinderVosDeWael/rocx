use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const BMP: &[u8] = include_bytes!("fixtures/physical-inline-bmp.docx");
const PNG: &[u8] = include_bytes!("fixtures/physical-inline-png.docx");

#[test]
fn bmp_reuses_atomic_picture_placement_and_does_not_create_body_stops() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let png = session.open_sized_section_pages(PNG).unwrap();
    let bmp = session.open_sized_section_pages(BMP).unwrap();
    let g = bmp.geometry();
    assert_eq!(g.rows, png.geometry().rows);
    assert_eq!(g.layout.reuse.page_hits, 3);
    let [image] = g.page_images(1).unwrap() else {
        panic!("expected one atomic BMP");
    };
    assert_eq!(image.part_name.as_ref(), "word/media/image1.bmp");
    assert_eq!(image.mime_type, "image/bmp");
    assert_eq!(
        (
            image.body_index,
            image.x,
            image.top,
            image.width,
            image.height
        ),
        (1, 640, 640, 2560, 2176)
    );
    assert!(g.image_bytes(&image.part_name).unwrap().starts_with(b"BM"));
    assert!(g.image_png(&image.part_name).is_none());
    assert!(g.hit_test(1, image.x + 10, image.top + 10).is_none());
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let bytes = bmp
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let after = session.open_sized_section_pages(&bytes).unwrap();
    assert_eq!(g.page_images(1), after.geometry().page_images(1));
    assert_eq!(
        g.image_bytes(&image.part_name),
        after.geometry().image_bytes(&image.part_name)
    );
}

#[test]
fn bmp_fails_closed_when_truncated_or_misdeclared() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    for (input, diagnostic) in [
        (
            include_bytes!("fixtures/physical-inline-bmp-truncated.docx").as_slice(),
            "body block 1: BMP pixel extent must exactly match the padded rows",
        ),
        (
            include_bytes!("fixtures/physical-inline-bmp-wrong-mime.docx").as_slice(),
            "body block 1: expected a PNG signature and IHDR chunk",
        ),
    ] {
        assert_eq!(
            session.open_sized_section_pages(input).err().unwrap(),
            diagnostic
        );
    }
    assert!(session.open_sized_section_pages(BMP).is_ok());
}
