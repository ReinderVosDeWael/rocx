use rocx_layout::{Affinity, LayoutSession, TextPoint};

const CROPPED: &[u8] = include_bytes!("fixtures/physical-inline-crop.docx");

#[test]
fn source_crop_changes_only_paint_and_keeps_the_original_media() {
    let mut engine =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let original = engine
        .open_sized_section_pages(include_bytes!("fixtures/physical-inline-bmp.docx"))
        .unwrap();
    let cropped = engine.open_sized_section_pages(CROPPED).unwrap();
    let g = cropped.geometry();
    assert_eq!(g.rows, original.geometry().rows);
    assert_eq!(g.layout.reuse.page_hits, 3);
    let mut expected = original.geometry().page_images(1).unwrap()[0].clone();
    expected.crop = Some([50_000, 50_000, 0, 0]);
    assert_eq!(g.page_images(1).unwrap(), &[expected.clone()]);
    assert_eq!(
        g.image_bytes(&expected.part_name),
        original.geometry().image_bytes(&expected.part_name)
    );
    assert_eq!(g.hit_test(1, expected.x + 10, expected.top + 10), None);
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = cropped
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = engine.open_sized_section_pages(&edited).unwrap();
    assert_eq!(reopened.geometry().page_images(1), g.page_images(1));
    assert_eq!(
        reopened.geometry().image_bytes(&expected.part_name),
        g.image_bytes(&expected.part_name)
    );
    assert_eq!(
        engine
            .open_sized_section_pages(include_bytes!("fixtures/physical-inline-crop-empty.docx"))
            .err()
            .as_deref(),
        Some("body block 1: picture crop requires a nonempty source rectangle")
    );
}
