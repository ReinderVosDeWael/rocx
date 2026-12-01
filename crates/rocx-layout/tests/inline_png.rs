use std::sync::Arc;

use rocx_layout::{Affinity, CaretMove, LayoutSession, TextPoint};

const SOURCE: &[u8] = include_bytes!("fixtures/physical-inline-png.docx");
const ALTERNATE: &[u8] = include_bytes!("fixtures/physical-inline-png-alternate.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn image_only_sheet_stays_atomic_and_replacing_media_reuses_placed_pages() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(SOURCE).is_err());
    let opened = session.open_sized_section_pages(SOURCE).unwrap();
    let geometry = opened.geometry();
    assert_eq!(
        geometry
            .rows
            .iter()
            .map(|rows| rows.len())
            .collect::<Vec<_>>(),
        [1, 0, 1]
    );
    assert!(geometry.layout.paragraphs[1].is_empty());
    let [image] = geometry.page_images(1).unwrap() else {
        panic!("one image expected");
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
    assert_eq!(image.part_name.as_ref(), "word/media/image1.png");
    assert_eq!(image.mime_type, "image/png");
    let a = geometry.image_png(&image.part_name).unwrap();
    assert_eq!(geometry.image_bytes(&image.part_name), Some(a));
    assert!(a.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(geometry.page_images(0).unwrap().is_empty());
    assert!(geometry.page_images(3).is_none());
    assert!(geometry.image_png("word/media/other.png").is_none());
    assert_eq!(geometry.hit_test(1, image.x + 20, image.top + 20), None);
    let caret = geometry
        .visual_position(
            TextPoint {
                paragraph: 0,
                offset: 6,
            },
            Affinity::Upstream,
            None,
        )
        .unwrap();
    let after = geometry.move_caret(&caret, CaretMove::Right).unwrap();
    assert_eq!(
        after.point,
        TextPoint {
            paragraph: 2,
            offset: 0
        }
    );
    let alternate = session.open_sized_section_pages(ALTERNATE).unwrap();
    let revised = alternate.geometry();
    assert_eq!(revised.layout.reuse.page_hits, 3);
    assert_eq!(revised.layout.reuse.line_hits, 2);
    assert!(Arc::ptr_eq(&geometry.rows[1], &revised.rows[1]));
    assert_eq!(geometry.page_images(1), revised.page_images(1));
    assert_ne!(a, revised.image_png(&image.part_name).unwrap());
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(reopened.geometry().image_png(&image.part_name).unwrap(), a);
}
