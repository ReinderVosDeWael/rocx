use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn office_math_controls_reject_without_converting_operators_to_body_text() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let literal = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-math-fraction-literal.docx"
        ))
        .unwrap();
    assert!(
        literal
            .geometry()
            .caret_box(
                TextPoint {
                    paragraph: 1,
                    offset: 6,
                },
                Affinity::Downstream,
            )
            .is_some()
    );
    for bytes in [
        include_bytes!("fixtures/physical-math-fraction-stacked.docx").as_slice(),
        include_bytes!("fixtures/physical-math-fraction-linear.docx").as_slice(),
        include_bytes!("fixtures/physical-math-fraction-mixed.docx").as_slice(),
    ] {
        assert_eq!(
            session.open_sized_section_pages(bytes).err().as_deref(),
            Some(
                "body block 1: unsupported {http://schemas.openxmlformats.org/officeDocument/2006/math}oMath"
            )
        );
    }
}
