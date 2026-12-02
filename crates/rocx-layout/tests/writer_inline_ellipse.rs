use rocx_layout::LayoutSession;

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const WRITER: &[u8] = include_bytes!("fixtures/application-corpus/writer-inline-ellipse.docx");
const CONTROL: &[u8] = include_bytes!("fixtures/physical-inline-png.docx");

#[test]
fn authored_inline_ellipse_fails_closed_at_the_alternate_content_run() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let control = session.open_sized_section_pages(CONTROL).unwrap();
    assert!(session.open_sized_pages(WRITER).is_err());
    assert_eq!(
        session
            .open_sized_section_pages(WRITER)
            .err()
            .expect("the WPS choice must not be published without shape ink"),
        concat!(
            "body block 1: run 0: unsupported ",
            "{http://schemas.openxmlformats.org/markup-compatibility/2006}AlternateContent"
        )
    );
    let reopened = session.open_sized_section_pages(CONTROL).unwrap();
    assert_eq!(control.geometry().rows, reopened.geometry().rows);
    assert_eq!(
        control.geometry().page_images(1),
        reopened.geometry().page_images(1)
    );
    assert_eq!(
        reopened.geometry().layout.reuse.page_hits,
        reopened.geometry().rows.len()
    );
}
