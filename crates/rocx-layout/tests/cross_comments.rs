use rocx_layout::{Affinity, LayoutSession, TextPoint};

const PLAIN: &[u8] = include_bytes!("fixtures/physical-cross-comments-plain.docx");
const LINKED: &[u8] = include_bytes!("fixtures/physical-cross-comments-linked.docx");
const SECTION: &[u8] = include_bytes!("fixtures/physical-cross-comments-section.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn crossing_comments_keep_two_source_endpoints_without_paint_or_editing_the_range() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let plain = session.open_sized_section_pages(PLAIN).unwrap();
    let marked = session.open_sized_section_pages(LINKED).unwrap();
    let g = marked.geometry();
    assert_eq!(g.rows, plain.geometry().rows);
    assert_eq!(g.rows.len(), 6);
    let [first, second] = g.comment_ranges() else {
        panic!("expected overlapping comments")
    };
    assert_eq!(
        (first.paragraph, first.start, first.end_paragraph, first.end),
        (0, 1, Some(3), 1)
    );
    assert_eq!(
        (
            second.paragraph,
            second.start,
            second.end_paragraph,
            second.end
        ),
        (1, 1, Some(4), 1)
    );
    assert!(first.paragraphs[1][1].bold);
    let first_start = TextPoint {
        paragraph: first.paragraph,
        offset: first.start,
    };
    let first_end = TextPoint {
        paragraph: first.end_paragraph.unwrap(),
        offset: first.end,
    };
    let box_at = |point| g.caret_box(point, Affinity::Downstream).unwrap();
    assert_eq!((box_at(first_start).page, box_at(first_end).page), (0, 3));
    assert_eq!(
        g.selection_rects(first_start, first_end),
        plain.geometry().selection_rects(first_start, first_end),
    );
    for paragraph in 0..5 {
        let caret = box_at(TextPoint {
            paragraph,
            offset: 1,
        });
        let error = marked
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap_err();
        assert!(
            error.contains("comment paragraphs are read-only"),
            "{error}"
        );
    }
    let caret = box_at(TextPoint {
        paragraph: 5,
        offset: 2,
    });
    let preview = marked
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&preview).unwrap();
    assert_eq!(reopened.geometry().comment_ranges(), g.comment_ranges());
    let error = session.open_sized_section_pages(SECTION).err().unwrap();
    assert!(
        error.contains("comments cannot cross a section boundary"),
        "{error}"
    );
}
