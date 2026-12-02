use std::sync::Arc;

use rocx_layout::{Affinity, LayoutSession, TextPoint};

const GIF: &[u8] = include_bytes!("fixtures/physical-inline-gif.docx");
const JPEG: &[u8] = include_bytes!("fixtures/physical-inline-jpeg.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn static_gif_reuses_placement_without_an_editable_text_position() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let jpeg = session.open_sized_section_pages(JPEG).unwrap();
    let opened = session.open_sized_section_pages(GIF).unwrap();
    let geometry = opened.geometry();
    assert_eq!(geometry.layout.reuse.page_hits, 3);
    assert!(Arc::ptr_eq(&geometry.rows[1], &jpeg.geometry().rows[1]));
    let [image] = geometry.page_images(1).unwrap() else {
        panic!("expected one GIF placement");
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
    assert_eq!(image.mime_type, "image/gif");
    assert_eq!(image.part_name.as_ref(), "word/media/image1.gif");
    let media = geometry.image_bytes(&image.part_name).unwrap();
    assert!(media.starts_with(b"GIF87a") && media.ends_with(b"\x3b"));
    assert!(geometry.image_png(&image.part_name).is_none());
    assert!(geometry.rows[1].is_empty());
    assert!(geometry.hit_test(1, 1000, 1000).is_none());
    assert!(opened.preview_insert(1, 1000, 1000, "!").is_err());

    let position = geometry
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = opened
        .preview_insert(position.page, position.x, position.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(
        reopened.geometry().image_bytes(&image.part_name),
        Some(media)
    );
    let cold = LayoutSession::new(FONT.to_vec(), 768)
        .unwrap()
        .open_sized_section_pages(GIF)
        .unwrap();
    assert_eq!(geometry.rows, cold.geometry().rows);
    assert_eq!(geometry.page_images(1), cold.geometry().page_images(1));
}

#[test]
fn malformed_and_animated_gifs_fail_at_the_body_block_without_publishing_pages() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    for (source, expected) in [
        (
            include_bytes!("fixtures/physical-inline-gif-animated.docx").as_slice(),
            "GIF extensions are unsupported",
        ),
        (
            include_bytes!("fixtures/physical-inline-gif-truncated.docx").as_slice(),
            "invalid GIF data",
        ),
        (
            include_bytes!("fixtures/physical-inline-gif-wrong-mime.docx").as_slice(),
            "PNG signature",
        ),
    ] {
        let error = session
            .open_sized_section_pages(source)
            .err()
            .expect("guard");
        assert!(
            error.contains("body block 1") && error.contains(expected),
            "{error}"
        );
    }
    let first = session.open_sized_section_pages(GIF).unwrap();
    assert_eq!(first.geometry().layout.reuse.page_hits, 0);
}
