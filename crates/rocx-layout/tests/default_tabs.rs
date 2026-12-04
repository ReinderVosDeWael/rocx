use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn explicitly_selected_default_pitch_matches_authored_stops_and_source_hits() {
    let mut layout =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for (input, control, stops) in [
        (
            include_bytes!("fixtures/physical-default-tabs-300.docx").as_slice(),
            include_bytes!("fixtures/physical-default-tabs-300-explicit.docx").as_slice(),
            [960, 1920, 2880],
        ),
        (
            include_bytes!("fixtures/physical-default-tabs-480.docx").as_slice(),
            include_bytes!("fixtures/physical-default-tabs-480-explicit.docx").as_slice(),
            [1536, 3072, 3072],
        ),
    ] {
        assert!(layout.open_sized_pages(input).is_err());
        let reference = layout.open_sized_section_pages(control).unwrap();
        let opened = layout.open_sized_section_pages(input).unwrap();
        let g = opened.geometry();
        assert_eq!(g.rows, reference.geometry().rows);
        assert_eq!(g.layout.paragraphs, reference.geometry().layout.paragraphs);
        assert_eq!(g.rows.len(), 1);
        for ((paragraph, offset), stop) in [(0, 2), (0, 4), (1, 5)].into_iter().zip(stops) {
            let point = TextPoint { paragraph, offset };
            let caret = g.caret_box(point, Affinity::Downstream).unwrap();
            assert_eq!(caret.x - g.rows[0][paragraph].x, stop);
            assert_eq!(
                g.hit_test(caret.page, caret.x, caret.top),
                Some((paragraph, offset))
            );
        }
        let before = g
            .caret_box(
                TextPoint {
                    paragraph: 0,
                    offset: 0,
                },
                Affinity::Downstream,
            )
            .unwrap();
        assert!(
            opened
                .preview_insert(before.page, before.x, before.top, "!")
                .is_err()
        );
        let neighbor = g
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let preview = opened
            .preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
            .unwrap();
        let next = layout.open_sized_section_pages(&preview).unwrap();
        let after_tab = next
            .geometry()
            .caret_box(
                TextPoint {
                    paragraph: 0,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        assert_eq!(after_tab.x - g.rows[0][0].x, stops[0]);
    }
}

#[test]
fn changing_default_pitch_invalidates_only_the_tabbed_rows_and_affected_page() {
    let mut layout =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let original = layout
        .open_sized_section_pages(include_bytes!("fixtures/physical-default-tabs-300.docx"))
        .unwrap();
    let revised = layout
        .open_sized_section_pages(include_bytes!("fixtures/physical-default-tabs-480.docx"))
        .unwrap();
    assert_eq!(revised.geometry().layout.reuse.shaped_hits, 3);
    assert_eq!(revised.geometry().layout.reuse.line_hits, 1);
    assert_eq!(revised.geometry().layout.reuse.page_hits, 0);
    assert_ne!(
        revised.geometry().layout.paragraphs[0],
        original.geometry().layout.paragraphs[0]
    );
}
