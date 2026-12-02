use rocx_layout::LayoutSession;

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const WRITER_SINGLE: &[u8] =
    include_bytes!("fixtures/application-corpus/writer-single-column.docx");
const WRITER_COLUMNS: &[u8] = include_bytes!("fixtures/application-corpus/writer-two-columns.docx");
const DEFAULT: &[u8] = include_bytes!("../../rocx-core/assets/default.docx");
const BRANDED: &[u8] = include_bytes!("../../../docs/website/branded_report_template.docx");
const GUARDED_CONTROL: &[u8] = include_bytes!("fixtures/physical-two-level-lists.docx");

#[test]
fn corpus_rejections_do_not_publish_incomplete_geometry_or_disturb_the_control() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = session.open_sized_section_pages(GUARDED_CONTROL).unwrap();
    assert_eq!(before.geometry().rows.len(), 2);
    for (name, input, expected) in [
        (
            "Writer single-column",
            WRITER_SINGLE,
            "styles: unsupported inherited run property w:rFonts",
        ),
        (
            "Writer two-column",
            WRITER_COLUMNS,
            "styles: unsupported inherited run property w:rFonts",
        ),
        (
            "repository default",
            DEFAULT,
            "section 0: empty section range is unsupported",
        ),
        (
            "branded report template",
            BRANDED,
            "styles: unsupported w:spacing in w:pPr",
        ),
    ] {
        let diagnostic = session
            .open_sized_section_pages(input)
            .err()
            .expect("unsupported input must not publish a geometry snapshot");
        assert_eq!(diagnostic, expected, "{name}");
    }
    let after = session.open_sized_section_pages(GUARDED_CONTROL).unwrap();
    assert_eq!(before.geometry().rows, after.geometry().rows);
    assert_eq!(
        after.geometry().layout.reuse.page_hits,
        after.geometry().rows.len()
    );
}
