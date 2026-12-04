use rocx_layout::LayoutSession;

#[test]
fn an_associated_heading_does_not_restyle_direct_numbered_paragraphs() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let control = session
        .open_sized_section_pages(include_bytes!("fixtures/physical-deep-decimal.docx"))
        .unwrap();
    for bytes in [
        include_bytes!("fixtures/physical-numbering-heading-implicit.docx").as_slice(),
        include_bytes!("fixtures/physical-numbering-heading-associated.docx").as_slice(),
    ] {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        assert_eq!(g.rows, control.geometry().rows);
        assert_eq!(g.layout.paragraphs, control.geometry().layout.paragraphs);
        for page in 0..g.rows.len() {
            assert_eq!(
                g.page_list_labels(page),
                control.geometry().page_list_labels(page)
            );
        }
    }
    let missing = include_bytes!("fixtures/physical-numbering-heading-missing.docx");
    let error = session.open_sized_section_pages(missing).err().unwrap();
    assert!(error.contains("existing unique paragraph style"), "{error}");
}
