use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn cross_paragraph_bookmarks_are_guarded_before_cross_sheet_projection() {
    let mut engine =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let plain = engine
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-cross-bookmarks-plain.docx"
        ))
        .unwrap();
    let g = plain.geometry();
    let endpoint = |paragraph, offset| {
        g.caret_box(TextPoint { paragraph, offset }, Affinity::Downstream)
            .unwrap()
    };
    assert_eq!((endpoint(1, 1).page, endpoint(2, 1).page), (1, 2));
    for marked in [
        include_bytes!("fixtures/physical-cross-bookmarks.docx").as_slice(),
        include_bytes!("fixtures/physical-cross-bookmarks-unmatched.docx").as_slice(),
    ] {
        assert_eq!(
            engine.open_sized_section_pages(marked).err().as_deref(),
            Some("body block 1: bookmark start requires an end in the same paragraph")
        );
    }
}
