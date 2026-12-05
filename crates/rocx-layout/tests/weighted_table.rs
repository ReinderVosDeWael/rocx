use rocx_layout::{Affinity, LayoutSession, StoryKind, TextPoint};

const BOOK: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const HEAVY: &[u8] = include_bytes!("fonts/DejaVuSans-Bold-subset.ttf");
const REGULAR: &[u8] = include_bytes!("fixtures/physical-weight-cell-regular.docx");
const OFF: &[u8] = include_bytes!("fixtures/physical-weight-cell-off.docx");
const BOLD: &[u8] = include_bytes!("fixtures/physical-weight-cell-bold.docx");

fn session() -> LayoutSession {
    LayoutSession::with_weight_pair(BOOK.to_vec(), HEAVY.to_vec()).unwrap()
}

#[test]
fn weighted_pinned_header_inherits_spacing_without_body_hits_or_footer_authority() {
    let mut engine = session();
    let plain = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-header-spacing-plain.docx"
        ))
        .unwrap();
    let spaced = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-header-spacing-spaced.docx"
        ))
        .unwrap();
    let a = plain.geometry().page_story(0, StoryKind::Header).unwrap();
    let b = spaced.geometry().page_story(0, StoryKind::Header).unwrap();
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    assert_eq!(a.rows[0].top, b.rows[0].top);
    assert!(b.rows[1].top > a.rows[1].top);
    for row in b.rows.iter() {
        assert_eq!(spaced.geometry().hit_test(0, row.x, row.top), None);
    }
    for (data, reason) in [
        (
            include_bytes!("fixtures/physical-weight-cell-header-spacing-narrow.docx").as_slice(),
            "header paragraph spacing does not fit its margin band",
        ),
        (
            include_bytes!("fixtures/physical-weight-cell-header-spacing-footer.docx").as_slice(),
            "inherited spacing is only supported in body flow",
        ),
    ] {
        let error = engine.open_weight_pair_table_pages(data).err().unwrap();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn weighted_body_and_cells_use_inherited_english_and_the_verified_theme_family() {
    let mut engine = session();
    let literal = include_bytes!("fixtures/physical-weight-cell-english.docx");
    let theme = include_bytes!("fixtures/physical-weight-cell-theme.docx");
    engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-spaced-kept.docx"
        ))
        .unwrap();
    let cold = engine.open_weight_pair_table_pages(literal).unwrap();
    assert_eq!(cold.geometry().layout.reuse.shaped_hits, 0);
    let themed = engine.open_weight_pair_table_pages(theme).unwrap();
    assert!(themed.geometry().layout.reuse.shaped_hits > 0);
    assert_eq!(cold.geometry().rows, themed.geometry().rows);
    assert_eq!(
        cold.geometry().page_table_rows(0),
        themed.geometry().page_table_rows(0)
    );
    let wrong = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-theme-wrong-face.docx"
        ))
        .err()
        .unwrap();
    assert!(
        wrong.contains(
            "theme requests Cambria; weighted table requires the pinned DejaVu Sans pair"
        ),
        "{wrong}"
    );
}

#[test]
fn kept_weighted_cells_reserve_inherited_spacing_without_stretching_ink() {
    let mut engine = session();
    let a = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-inherited-margins.docx"
        ))
        .unwrap();
    let b = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-spaced-kept.docx"
        ))
        .unwrap();
    let a = &a.geometry().page_table_rows(0).unwrap()[0];
    let b = &b.geometry().page_table_rows(0).unwrap()[0];
    assert_eq!(a.cells[0].lines, b.cells[0].lines);
    let a_rows = &a.cells[0].rows;
    let b_rows = &b.cells[0].rows;
    assert_eq!(
        a_rows[0].bottom - a_rows[0].top,
        b_rows[0].bottom - b_rows[0].top
    );
    assert!(b_rows[1].top - b_rows[0].top > a_rows[1].top - a_rows[0].top);
    assert!(b.bottom - a.bottom > 0);
    assert!(b.bottom - b_rows[1].bottom >= 640);
    let error = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-spaced-omitted.docx"
        ))
        .err()
        .unwrap();
    assert!(
        error.contains("weighted inherited spacing requires explicit w:cantSplit"),
        "{error}"
    );
}

#[test]
fn weighted_layout_keeps_variant_stories_in_the_book_face_and_out_of_body_hits() {
    let mut engine = session();
    let opened = engine
        .open_weight_pair_table_pages(include_bytes!("fixtures/physical-weight-cell-stories.docx"))
        .unwrap();
    let g = opened.geometry();
    assert_eq!(g.rows.len(), 2);
    let first = g.page_story(0, StoryKind::Header).unwrap();
    let even = g.page_story(1, StoryKind::Header).unwrap();
    assert_ne!(first.part_name, even.part_name);
    assert!(!first.inherited && even.inherited);
    for page in 0..2 {
        for kind in [StoryKind::Header, StoryKind::Footer] {
            let story = g.page_story(page, kind).unwrap();
            for row in story.rows.iter() {
                assert!(g.hit_test(page, row.x, row.top).is_none());
                assert!(
                    story.layout.paragraphs[row.paragraph][row.line]
                        .glyphs
                        .iter()
                        .all(|glyph| glyph.font_slot == 0)
                );
            }
        }
    }
    let error = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-stories-wrong-face.docx"
        ))
        .err()
        .unwrap();
    assert!(error.contains("Unpinned"), "{error}");
}

#[test]
fn weighted_table_uses_its_own_next_page_section_width() {
    let opened = session()
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-next-page.docx"
        ))
        .unwrap();
    let g = opened.geometry();
    assert_eq!(g.rows.len(), 2);
    assert_eq!(g.page_metrics(0).unwrap().spec.width, 150 * 64);
    assert_eq!(g.page_metrics(1).unwrap().spec.width, 165 * 64);
    let rows = g.page_table_rows(0).unwrap();
    assert!(!rows.is_empty());
    assert!(
        rows[0].cells[0]
            .lines
            .iter()
            .flat_map(|line| &line.glyphs)
            .any(|glyph| glyph.font_slot == 1)
    );
    assert!(g.page_table_rows(1).unwrap().is_empty());
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 3,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(caret.page, 1);
    assert_eq!(g.hit_test(caret.page, caret.x, caret.top), Some((3, 2)));
}

#[test]
fn omitted_weighted_row_properties_split_at_validated_line_bands() {
    let mut engine = session();
    let omitted = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-omitted-rows.docx"
        ))
        .unwrap();
    let kept = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-kept-rows.docx"
        ))
        .unwrap();
    let g = omitted.geometry();
    let first = &g.page_table_rows(0).unwrap()[0];
    let continuation = &g.page_table_rows(1).unwrap()[0];
    assert_eq!(
        (first.row, first.fragment_start, first.fragment_end),
        (0, 0, 1)
    );
    assert_eq!(
        (
            continuation.row,
            continuation.fragment_start,
            continuation.fragment_end
        ),
        (0, 1, 2)
    );
    assert!(kept.geometry().page_table_rows(0).unwrap().is_empty());
    assert!(
        first.cells[0].lines[0]
            .glyphs
            .iter()
            .any(|g| g.font_slot == 1)
    );
    for (page, fragment) in [(0, first), (1, continuation)] {
        let row = &fragment.cells[0].rows[0];
        assert!(g.hit_test(page, row.x, row.top).is_none());
    }
}

#[test]
fn inert_table_normal_insets_match_the_equivalent_direct_weighted_insets() {
    let mut engine = session();
    let direct = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-direct-margins.docx"
        ))
        .unwrap();
    let inherited = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-inherited-margins.docx"
        ))
        .unwrap();
    let a = direct.geometry();
    let b = inherited.geometry();
    assert_eq!(a.rows, b.rows);
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    for page in 0..a.rows.len() {
        assert_eq!(a.page_table_rows(page), b.page_table_rows(page));
    }
}

#[test]
fn inert_look_does_not_change_weighted_cell_geometry() {
    let mut engine = session();
    let control = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-centered.docx"
        ))
        .unwrap();
    let looked = engine
        .open_weight_pair_table_pages(include_bytes!("fixtures/physical-weight-cell-look.docx"))
        .unwrap();
    let a = control.geometry();
    let b = looked.geometry();
    assert_eq!(a.rows, b.rows);
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    assert_eq!(a.page_table_rows(0), b.page_table_rows(0));
}

#[test]
fn direct_center_alignment_moves_body_text_without_moving_weighted_cells() {
    let mut engine = session();
    let plain = engine.open_weight_pair_table_pages(BOLD).unwrap();
    let centered = engine
        .open_weight_pair_table_pages(include_bytes!(
            "fixtures/physical-weight-cell-centered.docx"
        ))
        .unwrap();
    let a = plain.geometry();
    let b = centered.geometry();
    assert_eq!(a.page_table_rows(0), b.page_table_rows(0));
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    let width = a.layout.paragraphs[0][0].width;
    let page = b.page_metrics(0).unwrap().spec;
    assert_eq!(
        b.rows[0][0].x,
        page.left + (page.width - page.left - page.right - width) / 2
    );
    assert!(b.rows[0][0].x > a.rows[0][0].x);
    let point = TextPoint {
        paragraph: 0,
        offset: 2,
    };
    let caret = b.caret_box(point, Affinity::Downstream).unwrap();
    assert_eq!(b.hit_test(caret.page, caret.x, caret.top), Some((0, 2)));
}

#[test]
fn bold_cell_changes_wrap_and_row_height_without_becoming_body_text() {
    let mut engine = session();
    let regular = engine.open_weight_pair_table_pages(REGULAR).unwrap();
    let off = engine.open_weight_pair_table_pages(OFF).unwrap();
    let regular = regular.geometry();
    let off = off.geometry();
    assert_eq!(regular.page_table_rows(0), off.page_table_rows(0));
    assert_eq!(off.layout.reuse.page_hits, 1);
    let opened = engine.open_weight_pair_table_pages(BOLD).unwrap();
    let bold = opened.geometry();
    let a = regular.page_table_rows(0).unwrap();
    let b = bold.page_table_rows(0).unwrap();
    assert_eq!(a.len(), 2);
    assert_eq!(b.len(), 2);
    assert_eq!(bold.layout.reuse.page_hits, 0);
    assert_eq!(a[0].top, b[0].top);
    assert_eq!(a[0].cells[1], b[0].cells[1]);
    assert_eq!(
        (a[0].cells[0].lines.len(), b[0].cells[0].lines.len()),
        (1, 2)
    );
    assert_eq!(b[0].cells[0].lines[1].start, 10);
    assert!(
        b[0].cells[0].lines[0]
            .glyphs
            .iter()
            .any(|g| g.font_slot == 1)
    );
    for glyph in b[0].cells[0].lines.iter().flat_map(|line| &line.glyphs) {
        assert_eq!(glyph.font_slot, u8::from((3..9).contains(&glyph.cluster)));
    }
    let delta = b[0].bottom - a[0].bottom;
    assert!(delta > 0);
    assert_eq!(b[1].top - a[1].top, delta);
    assert_eq!(bold.rows[0][1].top - regular.rows[0][1].top, delta);
    assert_eq!(
        bold.rows[0].iter().map(|r| r.paragraph).collect::<Vec<_>>(),
        [0, 2]
    );

    let cell = &b[0].cells[0].rows[0];
    assert_eq!(bold.hit_test(0, cell.x, cell.top), None);
    let point = |paragraph, offset| TextPoint { paragraph, offset };
    assert!(bold.caret_box(point(1, 0), Affinity::Downstream).is_none());
    assert!(
        opened
            .preview_replace(point(1, 0), point(1, 0), "!")
            .is_err()
    );
    assert_eq!(
        bold.selection_rects(point(0, 0), point(2, 5))
            .unwrap()
            .len(),
        2
    );

    let cold = session().open_weight_pair_table_pages(BOLD).unwrap();
    assert_eq!(cold.geometry().page_table_rows(0), Some(b));
    assert_eq!(cold.geometry().rows, bold.rows);
    assert_eq!(
        engine
            .open_weight_pair_table_pages(BOLD)
            .unwrap()
            .geometry()
            .layout
            .reuse
            .page_hits,
        1
    );
    let caret = bold.caret_box(point(2, 2), Affinity::Downstream).unwrap();
    let preview = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    assert_eq!(
        preview,
        cold.preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap()
    );
    let after = engine.open_weight_pair_table_pages(&preview).unwrap();
    assert_eq!(after.geometry().page_table_rows(0), Some(b));
}

#[test]
fn legacy_openers_do_not_inherit_weighted_table_authority() {
    let mut weighted = session();
    assert!(
        weighted
            .open_sized_section_pages(BOLD)
            .err()
            .unwrap()
            .contains("w:b")
    );
    assert!(
        weighted
            .open_weight_pair_section_pages(BOLD)
            .err()
            .unwrap()
            .contains("w:tbl")
    );
    let locked = include_bytes!("fixtures/physical-locked-weight-bold.docx");
    assert!(
        weighted
            .open_weight_pair_table_pages(locked)
            .err()
            .unwrap()
            .contains("w:sdt")
    );
    let mut single = LayoutSession::new(BOOK.to_vec(), 768).unwrap();
    assert!(
        single
            .open_weight_pair_table_pages(BOLD)
            .err()
            .unwrap()
            .contains("pinned weight-pair")
    );
}
