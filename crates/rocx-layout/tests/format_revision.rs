use rocx_layout::{Affinity, LayoutSession, TextPoint};

const BOOK: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const BOLD: &[u8] = include_bytes!("fonts/DejaVuSans-Bold-subset.ttf");
const REGULAR_TRACKED: &[u8] =
    include_bytes!("fixtures/physical-format-revision-regular-tracked.docx");
const REGULAR_CONTROL: &[u8] =
    include_bytes!("fixtures/physical-format-revision-regular-control.docx");
const BOLD_TRACKED: &[u8] = include_bytes!("fixtures/physical-format-revision-bold-tracked.docx");
const BOLD_CONTROL: &[u8] = include_bytes!("fixtures/physical-format-revision-bold-control.docx");

#[test]
fn single_face_sectioned_flow_rejects_both_direct_weights_with_or_without_revision() {
    let mut layout = LayoutSession::new(BOOK.to_vec(), 768).unwrap();
    for bytes in [REGULAR_TRACKED, REGULAR_CONTROL, BOLD_TRACKED, BOLD_CONTROL] {
        assert_eq!(
            layout.open_sized_section_pages(bytes).err().as_deref(),
            Some("body block 1: run 1: unsupported w:b")
        );
    }
}

#[test]
fn tracked_run_paints_current_weight_and_remains_selectable_but_read_only() {
    let mut layout = LayoutSession::with_weight_pair(BOOK.to_vec(), BOLD.to_vec()).unwrap();
    for (tracked, control, painted_bold) in [
        (REGULAR_TRACKED, REGULAR_CONTROL, false),
        (BOLD_TRACKED, BOLD_CONTROL, true),
    ] {
        let comparison = layout
            .open_weight_pair_format_revision_pages(control)
            .unwrap();
        let opened = layout
            .open_weight_pair_format_revision_pages(tracked)
            .unwrap();
        let g = opened.geometry();
        assert_eq!(g.layout.paragraphs, comparison.geometry().layout.paragraphs);
        assert_eq!(g.rows, comparison.geometry().rows);
        assert_eq!(g.layout.reuse.page_hits, g.rows.len());
        assert_eq!(
            g.layout.paragraphs[1]
                .iter()
                .flat_map(|line| &line.glyphs)
                .any(|glyph| glyph.font_slot == 1),
            painted_bold
        );
        let start = TextPoint {
            paragraph: 1,
            offset: 4,
        };
        let end = TextPoint {
            paragraph: 1,
            offset: 15,
        };
        assert!(!g.selection_rects(start, end).unwrap().is_empty());
        let caret = g.caret_box(start, Affinity::Downstream).unwrap();
        assert_eq!(
            opened
                .preview_insert(caret.page, caret.x, caret.top, "!")
                .unwrap_err(),
            "tracked revision paragraphs are read-only in this layout profile"
        );
        let caret = g
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let preview = opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        let reopened = layout
            .open_weight_pair_format_revision_pages(&preview)
            .unwrap();
        assert_eq!(
            reopened.geometry().layout.paragraphs[1],
            g.layout.paragraphs[1]
        );
    }
}
