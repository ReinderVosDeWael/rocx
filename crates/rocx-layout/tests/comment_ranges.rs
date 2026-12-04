use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn comment_range_controls_do_not_silently_drop_unsupported_anchors() {
    let mut engine =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let plain = engine
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-comment-ranges-plain.docx"
        ))
        .unwrap();
    for offset in 1..=4 {
        assert!(
            plain
                .geometry()
                .caret_box(
                    TextPoint {
                        paragraph: 0,
                        offset
                    },
                    Affinity::Downstream
                )
                .is_some()
        );
    }
    for marked in [
        include_bytes!("fixtures/physical-comment-ranges-simple.docx").as_slice(),
        include_bytes!("fixtures/physical-comment-ranges-rich.docx").as_slice(),
        include_bytes!("fixtures/physical-comment-ranges-metadata.docx").as_slice(),
    ] {
        assert_eq!(
            engine.open_sized_section_pages(marked).err().as_deref(),
            Some("body block 0: unsupported w:commentRangeStart")
        );
    }
}
