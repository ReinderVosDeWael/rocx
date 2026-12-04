use rocx_layout::{Affinity, LayoutSession, TextPoint};

const TIFF: &[u8] = include_bytes!("fixtures/physical-inline-tiff.docx");

#[test]
fn tiff_preserves_source_bytes_and_reuses_placement_with_bmp_paint() {
    let mut layout =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let bmp = layout
        .open_sized_section_pages(include_bytes!("fixtures/physical-inline-bmp.docx"))
        .unwrap();
    let opened = layout.open_sized_section_pages(TIFF).unwrap();
    let g = opened.geometry();
    assert_eq!(g.rows, bmp.geometry().rows);
    assert_eq!(g.layout.reuse.page_hits, 3);
    let [image] = g.page_images(1).unwrap() else {
        panic!("expected one TIFF")
    };
    let part = image.part_name.as_ref();
    assert_eq!(
        (part, image.mime_type),
        ("word/media/image1.tiff", "image/tiff")
    );
    let source = g.image_bytes(part).unwrap();
    assert!(source.starts_with(b"II\x2a\0"));
    assert!(g.image_png(part).is_none());
    let (mime, paint) = g.image_paint(part).unwrap();
    assert_eq!(mime, "image/bmp");
    assert_eq!(
        &paint[54..],
        &bmp.geometry().image_bytes("word/media/image1.bmp").unwrap()[54..]
    );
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
    let preview = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let next = layout.open_sized_section_pages(&preview).unwrap();
    assert_eq!(next.geometry().image_bytes(part), Some(source));
    assert_eq!(next.geometry().image_paint(part), Some((mime, paint)));
}

#[test]
fn incomplete_or_misdeclared_tiff_is_rejected() {
    let mut layout =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let truncated = include_bytes!("fixtures/physical-inline-tiff-truncated.docx");
    assert_eq!(
        layout.open_sized_section_pages(truncated).err().as_deref(),
        Some("body block 1: TIFF strip is truncated or has trailing bytes")
    );
    let wrong_mime = include_bytes!("fixtures/physical-inline-tiff-wrong-mime.docx");
    assert_eq!(
        layout.open_sized_section_pages(wrong_mime).err().as_deref(),
        Some("body block 1: expected a PNG signature and IHDR chunk")
    );
}
