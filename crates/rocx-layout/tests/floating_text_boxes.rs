use rocx_layout::{Affinity, LayoutSession, TextPoint};

macro_rules! specimen {
    ($name:literal) => {
        include_bytes!(concat!(
            "fixtures/physical-floating-textbox-",
            $name,
            ".docx"
        ))
        .as_slice()
    };
}

#[test]
fn a_floating_text_box_follows_its_anchor_sheet_without_reserving_body_space() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let mut owner_pages = Vec::new();
    for (source, control) in [
        (specimen!("normal"), specimen!("normal-control")),
        (specimen!("short"), specimen!("short-control")),
    ] {
        let opened = session.open_sized_section_pages(source).unwrap();
        let blank = session.open_sized_section_pages(control).unwrap();
        let g = opened.geometry();
        assert_eq!(g.rows, blank.geometry().rows);
        let (page, box_) = (0..g.rows.len())
            .find_map(|page| {
                let [box_] = g.page_text_boxes(page)? else {
                    return None;
                };
                Some((page, box_))
            })
            .unwrap();
        assert_eq!(
            (box_.x, box_.top, box_.width, box_.height),
            (112 * 64, 28 * 64, 84 * 64, 44 * 64)
        );
        assert!(box_.floating);
        assert_eq!(box_.body_index, 6);
        assert_eq!(
            (box_.lines[0].label.baseline, box_.lines[1].label.baseline),
            (1257, 2003)
        );
        assert_eq!(
            box_.lines
                .iter()
                .map(|line| line.label.text.as_str())
                .collect::<Vec<_>>(),
            ["First line", "Second line"]
        );
        assert_eq!(
            (0..g.rows.len())
                .map(|i| g.page_text_boxes(i).unwrap().len())
                .sum::<usize>(),
            1
        );
        assert!(
            g.hit_test(page, box_.x + 461, box_.top + box_.lines[0].label.baseline)
                .is_none()
        );
        let anchor = g
            .caret_box(
                TextPoint {
                    paragraph: 6,
                    offset: 0,
                },
                Affinity::Downstream,
            )
            .unwrap();
        assert_eq!(anchor.page, page);
        assert!(
            opened
                .preview_insert(anchor.page, anchor.x, anchor.top, "!")
                .is_err()
        );
        let neighbor = g
            .caret_box(
                TextPoint {
                    paragraph: 7,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let edited = opened
            .preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
            .unwrap();
        let reopened = session.open_sized_section_pages(&edited).unwrap();
        assert_eq!(
            g.page_text_boxes(page),
            reopened.geometry().page_text_boxes(page)
        );
        if page == 0 {
            let prefix = g
                .caret_box(
                    TextPoint {
                        paragraph: 0,
                        offset: 1,
                    },
                    Affinity::Downstream,
                )
                .unwrap();
            let repaged = opened
                .preview_insert(prefix.page, prefix.x, prefix.top, &" Alpha".repeat(24))
                .unwrap();
            let reopened = session.open_sized_section_pages(&repaged).unwrap();
            let moved = reopened.geometry();
            let new_anchor = moved
                .caret_box(
                    TextPoint {
                        paragraph: 6,
                        offset: 0,
                    },
                    Affinity::Downstream,
                )
                .unwrap();
            assert!(new_anchor.page > 0);
            assert!(moved.page_text_boxes(0).unwrap().is_empty());
            assert_eq!(g.page_text_boxes(0), moved.page_text_boxes(new_anchor.page));
        }
        owner_pages.push(page);
    }
    assert_eq!(owner_pages, [0, 1]);
}

#[test]
fn wrapping_behind_text_and_out_of_page_bounds_stay_guarded() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for (source, diagnostic) in [
        (
            specimen!("behind"),
            "floating text box requires behindDoc=false",
        ),
        (
            specimen!("square"),
            "expected wp:wrapNone, found wp:wrapSquare",
        ),
        (
            specimen!("beyond-page"),
            "floating text box is outside the page",
        ),
    ] {
        assert_eq!(
            session.open_sized_section_pages(source).err().unwrap(),
            format!("body block 6: {diagnostic}")
        );
    }
}
