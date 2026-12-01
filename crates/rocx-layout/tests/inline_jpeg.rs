use std::sync::Arc;

use rocx_layout::{Affinity, LayoutSession, TextPoint};

const JPEG: &[u8] = include_bytes!("fixtures/physical-inline-jpeg.docx");
const PNG: &[u8] = include_bytes!("fixtures/physical-inline-png.docx");
const TRUNCATED: &[u8] = include_bytes!("fixtures/physical-inline-jpeg-truncated.docx");
const WRONG_MIME: &[u8] = include_bytes!("fixtures/physical-inline-jpeg-wrong-mime.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn jpeg_changes_paint_but_not_placement_and_remains_byte_preserved() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let png = session.open_sized_section_pages(PNG).unwrap();
    assert!(session.open_sized_pages(JPEG).is_err());
    let opened = session.open_sized_section_pages(JPEG).unwrap();
    let geometry = opened.geometry();
    assert_eq!(geometry.layout.reuse.page_hits, 3);
    assert!(Arc::ptr_eq(&geometry.rows[1], &png.geometry().rows[1]));
    let [image] = geometry.page_images(1).unwrap() else {
        panic!("expected a single JPEG placement");
    };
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
    assert_eq!(image.part_name.as_ref(), "word/media/image1.jpg");
    assert_eq!(image.mime_type, "image/jpeg");
    let asset = geometry.image_bytes(&image.part_name).unwrap();
    assert!(asset.starts_with(b"\xff\xd8") && asset.ends_with(b"\xff\xd9"));
    assert!(geometry.image_png(&image.part_name).is_none());
    assert!(geometry.image_bytes("word/media/image1.png").is_none());
    assert!(geometry.rows[1].is_empty());
    assert!(geometry.hit_test(1, image.x, image.top).is_none());
    assert!(opened.preview_insert(1, image.x, image.top, "!").is_err());

    let position = geometry
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edit = opened
        .preview_insert(position.page, position.x, position.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edit).unwrap();
    assert_eq!(
        reopened.geometry().image_bytes(&image.part_name),
        Some(asset)
    );

    let mut fresh = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let cold = fresh.open_sized_section_pages(JPEG).unwrap();
    assert_eq!(geometry.rows, cold.geometry().rows);
    assert_eq!(geometry.page_images(1), cold.geometry().page_images(1));
}

#[test]
fn jpeg_signature_and_decode_failures_do_not_publish_layout() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    for (source, expected) in [
        (WRONG_MIME, "PNG signature"),
        (TRUNCATED, "invalid JPEG data"),
    ] {
        let error = session
            .open_sized_section_pages(source)
            .err()
            .expect("rejected input");
        assert!(
            error.contains("body block 1") && error.contains(expected),
            "{error}"
        );
    }
    let opened = session.open_sized_section_pages(JPEG).unwrap();
    assert_eq!(opened.geometry().layout.reuse.page_hits, 0);
}
