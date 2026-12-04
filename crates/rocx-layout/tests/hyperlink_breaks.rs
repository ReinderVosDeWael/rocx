use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn plain_line_break_positions_have_a_guarded_hyperlink_counterpart() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let control = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-hyperlink-break-plain.docx"
        ))
        .unwrap();
    let snapshot = control.geometry();
    let caret = |offset| {
        snapshot
            .caret_box(
                TextPoint {
                    paragraph: 0,
                    offset,
                },
                Affinity::Downstream,
            )
            .unwrap()
    };
    assert_eq!(caret(4).page, caret(10).page);
    assert!(caret(4).top < caret(10).top);
    for bytes in [
        include_bytes!("fixtures/physical-hyperlink-break-line.docx").as_slice(),
        include_bytes!("fixtures/physical-hyperlink-break-page.docx").as_slice(),
    ] {
        assert!(
            session
                .open_sized_section_pages(bytes)
                .err()
                .unwrap()
                .contains("w:hyperlink only supports direct text runs")
        );
    }
}
