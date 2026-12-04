use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn explicit_periodic_controls_resolve_while_settings_only_tabs_stay_guarded() {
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
        assert_eq!(
            layout.open_sized_section_pages(input).err().as_deref(),
            Some("body block 0: run 0: unsupported run content")
        );
        let opened = layout.open_sized_section_pages(control).unwrap();
        let g = opened.geometry();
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
    }
}
