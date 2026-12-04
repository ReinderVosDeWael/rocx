use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn overlapping_comment_stories_leave_body_placement_and_hits_unchanged() {
    let mut engine =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let plain = engine
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-comment-ranges-plain.docx"
        ))
        .unwrap();
    assert!(plain.geometry().comment_ranges().is_empty());
    for (bytes, rich, author) in [
        (
            include_bytes!("fixtures/physical-comment-ranges-simple.docx").as_slice(),
            false,
            "Editor",
        ),
        (
            include_bytes!("fixtures/physical-comment-ranges-rich.docx").as_slice(),
            true,
            "Editor",
        ),
        (
            include_bytes!("fixtures/physical-comment-ranges-metadata.docx").as_slice(),
            true,
            "Reviewer",
        ),
    ] {
        let opened = engine.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        assert_eq!(g.rows, plain.geometry().rows);
        assert_eq!(g.layout.reuse.page_hits, g.rows.len());
        let [first, second] = g.comment_ranges() else {
            panic!("expected two comment anchors");
        };
        assert_eq!(
            (first.id, first.paragraph, first.start, first.end),
            (0, 0, 1, 3)
        );
        assert_eq!(
            (second.id, second.paragraph, second.start, second.end),
            (1, 0, 2, 4)
        );
        assert_eq!(second.author.as_deref(), Some(author));
        assert_eq!(first.part_name, "word/comments.xml");
        assert_eq!(first.paragraphs[0][0].text, "First note");
        assert_eq!(first.paragraphs.len(), if rich { 2 } else { 1 });
        if rich {
            assert!(first.paragraphs[1][1].bold);
            assert_eq!(first.paragraphs[1][1].text, "emphasis");
            assert_eq!(first.paragraphs[1][2].text, "\n");
        }
        let caret = |paragraph, offset| {
            let point = TextPoint { paragraph, offset };
            let pair = |s: &rocx_layout::PhysicalSnapshot| s.caret_box(point, Affinity::Downstream);
            assert_eq!(pair(g), pair(plain.geometry()));
            pair(g).unwrap()
        };
        let start = caret(0, 1);
        assert!(
            opened
                .preview_insert(start.page, start.x, start.top, "!")
                .unwrap_err()
                .contains("read-only")
        );
        let neighbor = caret(1, 2);
        let preview = opened
            .preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
            .unwrap();
        // Reopening in a separate session keeps the metadata-only warm path above honest.
        let reopened =
            LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768)
                .unwrap()
                .open_sized_section_pages(&preview)
                .unwrap();
        assert_eq!(reopened.geometry().comment_ranges(), g.comment_ranges());
    }
    for (bytes, expected) in [
        (
            include_bytes!("fixtures/physical-comment-ranges-bad-reference.docx").as_slice(),
            "adjacent matching reference",
        ),
        (
            include_bytes!("fixtures/physical-comment-ranges-cluster.docx").as_slice(),
            "shaped caret boundary",
        ),
    ] {
        assert!(
            engine
                .open_sized_section_pages(bytes)
                .err()
                .unwrap()
                .contains(expected)
        );
    }
}
