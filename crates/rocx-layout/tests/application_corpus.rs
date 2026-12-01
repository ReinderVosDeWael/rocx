use rocx_layout::LayoutSession;

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const WRITER_SINGLE: &[u8] =
    include_bytes!("fixtures/application-corpus/writer-single-column.docx");
const WRITER_COLUMNS: &[u8] = include_bytes!("fixtures/application-corpus/writer-two-columns.docx");
const GUARDED_CONTROL: &[u8] = include_bytes!("fixtures/physical-two-level-lists.docx");

#[test]
fn writer_documents_do_not_silently_publish_incomplete_geometry() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(GUARDED_CONTROL).unwrap();
    for (input, expected) in [
        (
            WRITER_SINGLE,
            "body block 0 inline 1: inline page break requires a final standalone break run between ordinary nonempty text paragraphs in the same section",
        ),
        (WRITER_COLUMNS, "section 0: unsupported columnCount"),
    ] {
        let diagnostic = session
            .open_sized_section_pages(input)
            .err()
            .expect("unsupported input must not publish a geometry snapshot");
        assert_eq!(diagnostic, expected);
    }
    let after = session.open_sized_section_pages(GUARDED_CONTROL).unwrap();
    assert_eq!(before.geometry().rows, after.geometry().rows);
    assert_eq!(
        after.geometry().layout.reuse.page_hits,
        after.geometry().rows.len()
    );
}
