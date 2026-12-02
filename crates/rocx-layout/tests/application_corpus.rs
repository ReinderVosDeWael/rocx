use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const WRITER_SINGLE: &[u8] =
    include_bytes!("fixtures/application-corpus/writer-single-column.docx");
const WRITER_COLUMNS: &[u8] = include_bytes!("fixtures/application-corpus/writer-two-columns.docx");
const DEFAULT: &[u8] = include_bytes!("../../rocx-core/assets/default.docx");
const BRANDED: &[u8] = include_bytes!("../../../docs/website/branded_report_template.docx");
const GUARDED_CONTROL: &[u8] = include_bytes!("fixtures/physical-two-level-lists.docx");
const WRITER_INHERITED: &[u8] =
    include_bytes!("fixtures/application-corpus/writer-inherited-fonts.docx");
const WRITER_LATIN_ONLY: &[u8] =
    include_bytes!("fixtures/application-corpus/writer-inherited-fonts-latin-only.docx");
const WRITER_LOGICAL_START: &[u8] =
    include_bytes!("fixtures/application-corpus/writer-inherited-fonts-logical-start.docx");
const WRITER_INLINE_BREAK: &[u8] =
    include_bytes!("fixtures/application-corpus/writer-inherited-fonts-inline-break.docx");
const ALTERNATE: &[u8] = include_bytes!("fonts/NotoSans-subset.ttf");

fn writer_font_session(primary: &str) -> LayoutSession {
    LayoutSession::with_direct_fonts(
        primary.into(),
        FONT.to_vec(),
        "Layout Alternate".into(),
        ALTERNATE.to_vec(),
        768,
    )
    .unwrap()
}

#[test]
fn named_faces_still_reject_untouched_writer_styles_and_columns() {
    let mut session = writer_font_session("DejaVu Sans");
    for (input, expected) in [
        (
            WRITER_SINGLE,
            "styles: unsupported inherited run property w:kern",
        ),
        (WRITER_COLUMNS, "section 0: unsupported columnCount"),
    ] {
        assert_eq!(
            session.open_direct_font_section_pages(input).err().unwrap(),
            expected
        );
    }
}

#[test]
fn named_faces_reuse_break_before_geometry_without_editing_the_inline_break_paragraph() {
    let mut session = writer_font_session("DejaVu Sans");
    let control = session
        .open_direct_font_section_pages(WRITER_LOGICAL_START)
        .unwrap();
    let inline = session
        .open_direct_font_section_pages(WRITER_INLINE_BREAK)
        .unwrap();
    let geometry = inline.geometry();
    assert_eq!(geometry.rows, control.geometry().rows);
    assert_eq!(
        geometry.layout.paragraphs,
        control.geometry().layout.paragraphs
    );
    assert_eq!(geometry.layout.reuse.page_hits, 2);
    assert_eq!(geometry.rows[0][0].paragraph, 0);
    assert_eq!(geometry.rows[1][0].paragraph, 1);
    let caret = |paragraph, offset| {
        geometry.caret_box(TextPoint { paragraph, offset }, Affinity::Downstream)
    };
    let end = "The orchard gate opens at dawn.".len().try_into().unwrap();
    let last = caret(0, end).unwrap();
    assert_eq!(
        geometry.hit_test(last.page, last.x, last.top),
        Some((0, end))
    );
    assert!(caret(0, end + 1).is_none());
    assert_eq!(
        inline
            .preview_insert(last.page, last.x, last.top, "!")
            .unwrap_err(),
        "inline page-break paragraphs are read-only in this layout profile"
    );
    let initial = caret(1, 0).unwrap();
    assert_eq!(initial.page, 1);
    assert_eq!(
        geometry.hit_test(initial.page, initial.x, initial.top),
        Some((1, 0))
    );
    let edited = inline
        .preview_insert(initial.page, initial.x, initial.top, "!")
        .unwrap();
    let warm = session.open_direct_font_section_pages(&edited).unwrap();
    let cold = writer_font_session("DejaVu Sans")
        .open_direct_font_section_pages(&edited)
        .unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 1);
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    assert_eq!(
        warm.geometry().layout.paragraphs,
        cold.geometry().layout.paragraphs
    );
}

#[test]
fn named_faces_place_explicit_ltr_logical_start_like_physical_left() {
    let mut session = writer_font_session("DejaVu Sans");
    let left = session
        .open_direct_font_section_pages(WRITER_INHERITED)
        .unwrap();
    let start = session
        .open_direct_font_section_pages(WRITER_LOGICAL_START)
        .unwrap();
    let left = left.geometry();
    let geometry = start.geometry();
    assert_eq!(geometry.rows.len(), 2);
    assert_eq!(geometry.rows, left.rows);
    assert_eq!(geometry.layout.paragraphs, left.layout.paragraphs);
    assert_eq!(geometry.layout.reuse.page_hits, 2);
    for page in 0..2 {
        assert_eq!(geometry.page_metrics(page), left.page_metrics(page));
    }
    let point = TextPoint {
        paragraph: 2,
        offset: 2,
    };
    let caret = geometry.caret_box(point, Affinity::Downstream).unwrap();
    assert_eq!(caret.page, 1);
    assert_eq!(geometry.paragraph_font_slot(point.paragraph), Some(0));
    assert_eq!(
        geometry.hit_test(caret.page, caret.x, caret.top),
        Some((point.paragraph, point.offset)),
    );
    let edited = start
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let warm = session.open_direct_font_section_pages(&edited).unwrap();
    let cold = writer_font_session("DejaVu Sans")
        .open_direct_font_section_pages(&edited)
        .unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 1);
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    assert_eq!(
        warm.geometry().layout.paragraphs,
        cold.geometry().layout.paragraphs
    );
}

#[test]
fn writer_literal_inherited_slots_reuse_latin_geometry_without_admitting_other_text() {
    let mut session = writer_font_session("DejaVu Sans");
    let baseline = session
        .open_direct_font_section_pages(WRITER_LATIN_ONLY)
        .unwrap();
    let authored = session
        .open_direct_font_section_pages(WRITER_INHERITED)
        .unwrap();
    let snapshot = authored.geometry();
    let control = baseline.geometry();
    assert_eq!(snapshot.rows.len(), 2);
    assert_eq!(snapshot.rows, control.rows);
    assert_eq!(snapshot.layout.paragraphs, control.layout.paragraphs);
    assert_eq!(snapshot.layout.reuse.page_hits, 2);

    let point = TextPoint {
        paragraph: 2,
        offset: 2,
    };
    let caret = snapshot.caret_box(point, Affinity::Downstream).unwrap();
    assert_eq!(caret.page, 1);
    assert_eq!(
        snapshot.hit_test(caret.page, caret.x, caret.top),
        Some((point.paragraph, point.offset))
    );
    assert_eq!(snapshot.paragraph_font_slot(2), Some(0));
    for (input, scalar) in [("中", "4E2D"), ("क", "0915"), ("א", "05D0"), ("é", "00E9")] {
        let preview = authored
            .preview_insert(caret.page, caret.x, caret.top, input)
            .unwrap();
        assert_eq!(
            session
                .open_direct_font_section_pages(&preview)
                .err()
                .unwrap(),
            format!(
                "body block 2: unsupported text character U+{scalar}: inherited non-Latin font slots require printable ASCII"
            )
        );
    }
    let edited = authored
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let warm = session.open_direct_font_section_pages(&edited).unwrap();
    let cold = writer_font_session("DejaVu Sans")
        .open_direct_font_section_pages(&edited)
        .unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 1);
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    assert_eq!(
        warm.geometry().layout.paragraphs,
        cold.geometry().layout.paragraphs
    );

    assert_eq!(
        writer_font_session("Unmatched")
            .open_direct_font_section_pages(WRITER_INHERITED)
            .err()
            .unwrap(),
        "body block 0: unknown direct font \"DejaVu Sans\""
    );
}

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
            "styles: unsupported inherited run property w:rFonts",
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
