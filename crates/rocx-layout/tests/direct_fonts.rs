use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, StoryKind, TextPoint};

const PRIMARY: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ALTERNATE: &[u8] = include_bytes!("fonts/NotoSans-subset.ttf");
const ORIGINAL: &[u8] = include_bytes!("fixtures/physical-direct-faces.docx");
const UPDATED: &[u8] = include_bytes!("fixtures/physical-direct-faces-alt.docx");
const INHERITED: &[u8] = include_bytes!("fixtures/physical-inherited-faces.docx");
const INHERITED_UPDATED: &[u8] = include_bytes!("fixtures/physical-inherited-faces-alt.docx");
const SECTIONED: &[u8] = include_bytes!("fixtures/physical-sectioned-faces.docx");
const SECTIONED_UPDATED: &[u8] = include_bytes!("fixtures/physical-sectioned-faces-alt.docx");
const NAMED_STORIES: &[u8] = include_bytes!("fixtures/physical-named-page-stories.docx");
const DORMANT_ALTERNATE: &[u8] =
    include_bytes!("fixtures/physical-named-page-stories-dormant-alternate.docx");
const SPACING: &[u8] = include_bytes!("fixtures/physical-named-inherited-spacing-inherited.docx");
const SPACING_CONTROL: &[u8] =
    include_bytes!("fixtures/physical-named-inherited-spacing-control.docx");
const SPACING_STORY_DEFAULT: &[u8] =
    include_bytes!("fixtures/physical-named-inherited-spacing-story-default.docx");
const SPACING_STORY_STYLE: &[u8] =
    include_bytes!("fixtures/physical-named-inherited-spacing-story-style.docx");

fn catalog() -> LayoutSession {
    LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        PRIMARY.to_vec(),
        "Layout Alternate".into(),
        ALTERNATE.to_vec(),
        768,
    )
    .unwrap()
}

#[test]
fn inherited_complex_size_leaves_body_and_margin_geometry_and_hits_unchanged() {
    let mut engine = catalog();
    let control = engine
        .open_direct_font_section_pages(include_bytes!(
            "fixtures/physical-named-script-size-control.docx"
        ))
        .unwrap();
    let a = control.geometry();
    for input in [
        include_bytes!("fixtures/physical-named-script-size-defaults.docx").as_slice(),
        include_bytes!("fixtures/physical-named-script-size-style.docx").as_slice(),
    ] {
        let opened = engine.open_direct_font_section_pages(input).unwrap();
        let b = opened.geometry();
        assert_eq!(a.rows, b.rows);
        assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
        assert_eq!(b.layout.reuse.page_hits, 4);
        assert_eq!(b.paragraph_font_slot(0), Some(1));
        for paragraph in 0..9 {
            // Paragraph 1 is empty; its sole stop still has Latin metrics.
            for offset in 0..=if paragraph == 1 { 0 } else { 5 } {
                let point = TextPoint { paragraph, offset };
                let caret = b.caret_box(point, Affinity::Downstream).unwrap();
                assert_eq!(Some(caret), a.caret_box(point, Affinity::Downstream));
                assert_eq!(
                    b.hit_test(caret.page, caret.x, caret.top),
                    Some((paragraph, offset))
                );
            }
        }
        for (page, header, footer) in [(0, 2, 2), (1, 3, 3), (2, 1, 1), (3, 2, 3)] {
            for (kind, role, part) in [
                (StoryKind::Header, "header", header),
                (StoryKind::Footer, "footer", footer),
            ] {
                let story = b.page_story(page, kind).unwrap();
                let expected = a.page_story(page, kind).unwrap();
                assert_eq!(story.part_name.as_ref(), format!("word/{role}{part}.xml"));
                assert_eq!(story.inherited, page == 3 && kind == StoryKind::Header);
                assert_eq!(story.rows, expected.rows);
                assert_eq!(story.layout.paragraphs, expected.layout.paragraphs);
                assert_eq!(story.glyph_colors, expected.glyph_colors);
                for row in story.rows.iter() {
                    assert_eq!(b.hit_test(page, row.x, row.top), None);
                }
            }
        }
        let header = b.page_story(2, StoryKind::Header).unwrap();
        assert_eq!(header.rows.last().unwrap().paragraph, 1);
        assert!(header.layout.paragraphs[1][0].glyphs.is_empty());

        let caret = b
            .caret_box(
                TextPoint {
                    paragraph: 8,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let non_ascii_edit = opened
            .preview_insert(caret.page, caret.x, caret.top, "א")
            .unwrap();
        assert_eq!(
            catalog()
                .open_direct_font_section_pages(&non_ascii_edit)
                .err()
                .unwrap(),
            "body block 8: unsupported text character U+05D0: inherited w:szCs requires printable ASCII"
        );
    }
}

#[test]
fn named_complex_size_rejects_non_ascii_and_forced_script_runs() {
    for (input, expected) in [
        (
            include_bytes!("fixtures/physical-named-script-size-non-ascii-body.docx").as_slice(),
            "body block 0: unsupported text character U+05D0: inherited w:szCs requires printable ASCII",
        ),
        (
            include_bytes!("fixtures/physical-named-script-size-non-ascii-dormant.docx").as_slice(),
            "section 0 footer word/footer2.xml: word/footer2.xml block 0: unsupported text character U+05D0: inherited w:szCs requires printable ASCII",
        ),
        (
            include_bytes!("fixtures/physical-named-script-size-forced.docx").as_slice(),
            "section 0 header word/header3.xml: word/header3.xml block 0: run 0: unsupported w:cs",
        ),
    ] {
        assert_eq!(
            catalog()
                .open_direct_font_section_pages(input)
                .err()
                .unwrap(),
            expected
        );
    }
}

#[test]
fn named_body_spacing_scales_the_selected_faces_and_leaves_story_bands_unchanged() {
    let mut engine = catalog();
    let control = engine
        .open_direct_font_section_pages(SPACING_CONTROL)
        .unwrap();
    let opened = engine.open_direct_font_section_pages(SPACING).unwrap();
    let a = control.geometry();
    let b = opened.geometry();
    assert_eq!((a.rows.len(), b.rows.len()), (3, 4));
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    assert_eq!(b.layout.reuse.line_hits, 5);
    assert_eq!(b.layout.reuse.page_hits, 1); // Only the section boundary row.
    let caret = |g: &PhysicalSnapshot, paragraph, offset| {
        g.caret_box(TextPoint { paragraph, offset }, Affinity::Downstream)
            .unwrap()
    };
    for (p, natural, multiplier, before, slot) in [(0, 894, 276, 320, 0), (1, 1046, 300, 800, 1)] {
        let plain = caret(a, p, 0);
        let spaced = caret(b, p, 0);
        let second = caret(b, p, 6);
        assert_eq!(b.paragraph_font_slot(p), Some(slot));
        assert_eq!(spaced.page, p);
        assert_eq!(spaced.top, b.page_metrics(p).unwrap().spec.top + before);
        assert_eq!(caret(a, p, 6).top - plain.top, natural);
        assert_eq!(spaced.bottom - spaced.top, natural);
        assert_eq!(second.top - spaced.top, (natural * multiplier + 120) / 240);
        assert_eq!(b.hit_test(p, spaced.x, spaced.bottom + 1), None);
        for offset in [0, 2, 6, 8] {
            let plain = caret(a, p, offset);
            let spaced = caret(b, p, offset);
            assert_eq!(plain.x, spaced.x);
            assert_eq!(
                b.hit_test(spaced.page, spaced.x, spaced.top),
                Some((p, offset))
            );
        }
    }
    // An empty alternate row keeps the alternate metrics; a complete direct
    // pair and zero gaps reset the selected style rather than defaulting the font.
    let empty = caret(b, 3, 0);
    assert_eq!(b.paragraph_font_slot(3), Some(1));
    assert_eq!(empty.top, b.page_metrics(empty.page).unwrap().spec.top);
    assert_eq!(empty.bottom - empty.top, 1046);
    assert_eq!(caret(b, 4, 0).top - empty.top, 1046 + 320);
    for page in 0..b.rows.len() {
        let section = b.page_metrics(page).unwrap().section;
        let control_page = if section == 0 { 0 } else { 2 };
        for kind in [StoryKind::Header, StoryKind::Footer] {
            let actual = b.page_story(page, kind).unwrap();
            let expected = a.page_story(control_page, kind).unwrap();
            assert_eq!(actual.part_name, expected.part_name);
            assert_eq!(actual.inherited, section == 1);
            assert_eq!(actual.rows, expected.rows);
            assert_eq!(actual.layout.paragraphs, expected.layout.paragraphs);
            let row = &actual.rows[0];
            assert_eq!(row.bottom - row.top, 894);
            assert_eq!(b.hit_test(page, row.x, row.top), None);
            assert_eq!(
                opened
                    .preview_insert(page, row.x, row.top, "!")
                    .unwrap_err(),
                "no text at page point"
            );
        }
    }
    let point = caret(b, 4, 2);
    let edited = opened
        .preview_insert(point.page, point.x, point.top, "!")
        .unwrap();
    let doc = rocx::editor::ImportedDocument::open(SPACING).unwrap();
    let rocx::editor::BodyBlock::Paragraph(target) = &doc.body()[4] else {
        panic!("expected neighboring paragraph");
    };
    assert_eq!(
        edited,
        doc.preview_edits(rocx::editor::EditBatch {
            text_insertions: &[rocx::editor::TextInsertion {
                target: target.anchor.clone(),
                position: 2,
                text: "!".into(),
            }],
            ..Default::default()
        })
        .unwrap()
        .to_docx()
        .unwrap()
    );
    let warm = engine.open_direct_font_section_pages(&edited).unwrap();
    let cold = catalog().open_direct_font_section_pages(&edited).unwrap();
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    assert_eq!(
        warm.geometry().layout.paragraphs,
        cold.geometry().layout.paragraphs
    );
    assert_eq!(warm.geometry().layout.reuse.page_hits, 3);
    assert_eq!(b.rows[..3], warm.geometry().rows[..3]);
}

#[test]
fn named_faces_reject_inherited_spacing_in_default_and_dormant_margin_stories() {
    for (input, location) in [
        (
            SPACING_STORY_DEFAULT,
            "header word/header1.xml: word/header1.xml block 0",
        ),
        (
            SPACING_STORY_STYLE,
            "footer word/footer2.xml: word/footer2.xml block 0",
        ),
    ] {
        assert_eq!(
            catalog()
                .open_direct_font_section_pages(input)
                .err()
                .unwrap(),
            format!("section 0 {location}: inherited spacing is only supported in body flow")
        );
    }
}

#[test]
fn sectioned_named_faces_select_and_place_primary_header_and_footer_slots() {
    let mut engine = catalog();
    let opened = engine
        .open_direct_font_section_pages(NAMED_STORIES)
        .unwrap();
    let geometry = opened.geometry();
    assert_eq!(geometry.paragraph_font_slot(0), Some(1));
    assert_eq!(geometry.rows.len(), 4);
    for (page, header_part, footer_part) in [
        (0, "word/header2.xml", "word/footer2.xml"), // First
        (1, "word/header3.xml", "word/footer3.xml"), // Even
        (2, "word/header1.xml", "word/footer1.xml"), // Default
        (3, "word/header2.xml", "word/footer3.xml"), // Inherited first + explicit alias
    ] {
        let header = geometry.page_story(page, StoryKind::Header).unwrap();
        let footer = geometry.page_story(page, StoryKind::Footer).unwrap();
        assert_eq!(
            (header.part_name.as_ref(), footer.part_name.as_ref()),
            (header_part, footer_part)
        );
        assert_eq!(header.inherited, page == 3);
        assert!(!footer.inherited);
        let spec = geometry.page_metrics(page).unwrap().spec;
        assert!(header.rows.last().unwrap().bottom <= spec.top);
        assert!(footer.rows[0].top >= spec.height - spec.bottom);
        for row in [&header.rows[0], &footer.rows[0]] {
            assert!(geometry.hit_test(page, row.x, row.top).is_none());
        }
        if page != 2 {
            assert_eq!(footer.glyph_colors[0].rgb, [23, 87, 142]);
        }
    }
    let header = geometry.page_story(0, StoryKind::Header).unwrap();
    let mut primary = LayoutSession::new(PRIMARY.to_vec(), 768).unwrap();
    let control = primary.layout(&["Row 1".into()], 3840, 1).unwrap();
    assert_eq!(header.layout.paragraphs, control.paragraphs);
    assert_ne!(header.layout.paragraphs[0], geometry.layout.paragraphs[0]);
    assert_eq!(header.rows[0].bottom - header.rows[0].top, 894);

    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 8,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let preview = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let warm = engine.open_direct_font_section_pages(&preview).unwrap();
    let cold = catalog().open_direct_font_section_pages(&preview).unwrap();
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    assert!(warm.geometry().layout.reuse.page_hits >= 3);
    for page in 0..4 {
        for kind in [StoryKind::Header, StoryKind::Footer] {
            let story = geometry.page_story(page, kind).unwrap();
            for snapshot in [warm.geometry(), cold.geometry()] {
                let next = snapshot.page_story(page, kind).unwrap();
                assert_eq!(next.part_name, story.part_name);
                assert_eq!(next.rows, story.rows);
                assert_eq!(next.layout.paragraphs, story.layout.paragraphs);
                assert_eq!(next.glyph_colors, story.glyph_colors);
            }
        }
    }
}

#[test]
fn sectioned_named_faces_reject_alternate_font_even_in_dormant_story() {
    let error = catalog()
        .open_direct_font_section_pages(DORMANT_ALTERNATE)
        .err()
        .unwrap();
    assert_eq!(
        error,
        "section 0 footer word/footer2.xml: word/footer2.xml block 0: story requires primary font \"Layout Primary\", found \"Layout Alternate\""
    );
}

#[test]
fn a_paragraph_style_only_change_reflows_inherited_text_and_empty_rows() {
    let mut session = catalog();
    let original = session.open_direct_font_pages(INHERITED).unwrap();
    let changed = session.open_direct_font_pages(INHERITED_UPDATED).unwrap();
    let cold = catalog().open_direct_font_pages(INHERITED_UPDATED).unwrap();
    let before = original.geometry();
    let after = changed.geometry();
    for (geometry, slots) in [(before, [0, 1, 1, 1]), (after, [0, 0, 1, 0])] {
        assert_eq!(
            (0..4)
                .map(|p| geometry.paragraph_font_slot(p))
                .collect::<Vec<_>>(),
            slots.map(Some)
        );
    }
    assert_eq!(before.layout.paragraphs[0], after.layout.paragraphs[0]);
    assert_ne!(before.layout.paragraphs[1], after.layout.paragraphs[1]);
    assert_eq!(before.layout.paragraphs[2], after.layout.paragraphs[2]);
    let empty_height = |rows: &rocx_layout::PhysicalSnapshot| {
        let empty = rows
            .rows
            .iter()
            .flat_map(|page| page.iter())
            .find(|row| row.paragraph == 3)
            .unwrap();
        empty.bottom - empty.top
    };
    assert_ne!(empty_height(before), empty_height(after));
    assert_eq!(after.rows, cold.geometry().rows);
    assert_eq!(after.layout.paragraphs, cold.geometry().layout.paragraphs);
    let caret = after
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edit = changed
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_direct_font_pages(&edit).unwrap();
    assert_eq!(reopened.geometry().paragraph_font_slot(1), Some(0));
}

#[test]
fn direct_faces_change_geometry_without_changing_source_positions() {
    let mut session = catalog();
    let before = session.open_direct_font_pages(ORIGINAL).unwrap();
    let warm = session.open_direct_font_pages(UPDATED).unwrap();
    let cold = catalog().open_direct_font_pages(UPDATED).unwrap();
    let before = before.geometry();
    let after = warm.geometry();
    for (snapshot, expected) in [(before, [0, 0, 1]), (after, [0, 1, 1])] {
        assert_eq!(
            (0..3)
                .map(|p| snapshot.paragraph_font_slot(p))
                .collect::<Vec<_>>(),
            expected.map(Some),
        );
        assert_eq!(snapshot.paragraph_font_slot(3), None);
    }
    let geometry = &after.layout.paragraphs;
    assert_ne!(geometry[0][0].width, geometry[1][0].width);
    assert_eq!(geometry[1], geometry[2]);
    assert_eq!(before.layout.paragraphs[0], geometry[0]);
    assert_eq!(before.layout.paragraphs[2], geometry[2]);
    assert_eq!(cold.geometry().layout.paragraphs, after.layout.paragraphs);
    assert_eq!(cold.geometry().rows, after.rows);
    assert_eq!(after.layout.reuse.line_hits, 3);
    let point = TextPoint {
        paragraph: 2,
        offset: 2,
    };
    let caret = after.caret_box(point, Affinity::Downstream).unwrap();
    assert_eq!(
        after.hit_test(caret.page, caret.x, caret.top),
        Some((point.paragraph, point.offset))
    );
    let edited = warm
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let remade = session.open_direct_font_pages(&edited).unwrap();
    assert_eq!(remade.geometry().paragraph_font_slot(2), Some(1));
}

#[test]
fn explicit_font_declarations_are_opt_in_and_unknown_faces_fail() {
    let mut legacy = LayoutSession::new(PRIMARY.to_vec(), 768).unwrap();
    assert!(legacy.open_sized_pages(ORIGINAL).is_err());
    assert!(legacy.open_direct_font_pages(ORIGINAL).is_err());
    let mut wrong_names = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        PRIMARY.to_vec(),
        "Wrong Alternate".into(),
        ALTERNATE.to_vec(),
        768,
    )
    .unwrap();
    let error = wrong_names.open_direct_font_pages(ORIGINAL).err().unwrap();
    assert!(
        error.contains("body block 2: unknown direct font"),
        "{error}"
    );
}

#[test]
fn sectioned_face_changes_preserve_source_coordinates_and_reuse_the_other_section() {
    let mut session = catalog();
    let before = session.open_direct_font_section_pages(SECTIONED).unwrap();
    let warm = session
        .open_direct_font_section_pages(SECTIONED_UPDATED)
        .unwrap();
    let cold = catalog()
        .open_direct_font_section_pages(SECTIONED_UPDATED)
        .unwrap();
    for (opened, expected) in [(&before, [0, 0, 1, 1, 1]), (&warm, [0, 0, 0, 1, 0])] {
        let geometry = opened.geometry();
        assert_eq!(
            (0..5)
                .map(|p| geometry.paragraph_font_slot(p))
                .collect::<Vec<_>>(),
            expected.map(Some),
        );
        assert_eq!(geometry.paragraph_font_slot(5), None);
        for (index, rows) in geometry.rows.iter().enumerate() {
            let metrics = geometry.page_metrics(index).unwrap();
            assert_eq!(metrics.spec.width, [5120, 6912][metrics.section]);
            assert_eq!(metrics.spec.height, [4000, 5120][metrics.section]);
            assert!(
                rows.iter()
                    .all(|row| (row.paragraph >= 2) == (metrics.section == 1))
            );
        }
        let boundary = geometry
            .caret_box(
                TextPoint {
                    paragraph: 1,
                    offset: 0,
                },
                Affinity::Downstream,
            )
            .unwrap();
        assert_eq!(geometry.page_metrics(boundary.page).unwrap().section, 0);
        assert_eq!(
            geometry.hit_test(boundary.page, boundary.x, boundary.top),
            Some((1, 0))
        );
    }
    let after = warm.geometry();
    assert_eq!(before.geometry().rows[0], after.rows[0]);
    assert!(after.layout.reuse.page_hits >= 1);
    assert_ne!(
        before.geometry().layout.paragraphs[2],
        after.layout.paragraphs[2]
    );
    assert_eq!(
        before.geometry().layout.paragraphs[3],
        after.layout.paragraphs[3]
    );
    assert_eq!(after.rows, cold.geometry().rows);
    assert_eq!(after.layout.paragraphs, cold.geometry().layout.paragraphs);
    let empty_height = |snapshot: &rocx_layout::PhysicalSnapshot| {
        let row = snapshot
            .rows
            .iter()
            .flat_map(|page| page.iter())
            .find(|row| row.paragraph == 4)
            .unwrap();
        row.bottom - row.top
    };
    assert_ne!(empty_height(before.geometry()), empty_height(after));
    let caret = before
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(
        before.geometry().page_metrics(caret.page).unwrap().section,
        1
    );
    assert_eq!(
        before.geometry().hit_test(caret.page, caret.x, caret.top),
        Some((2, 2))
    );
    let edit = before
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_direct_font_section_pages(&edit).unwrap();
    assert_eq!(reopened.geometry().paragraph_font_slot(2), Some(1));
    assert_eq!(before.geometry().rows[0], reopened.geometry().rows[0]);
}

#[test]
fn sectioned_faces_fail_closed_without_substituting_a_face_or_admitting_other_layers() {
    let mut legacy = LayoutSession::new(PRIMARY.to_vec(), 768).unwrap();
    let error = legacy
        .open_direct_font_section_pages(SECTIONED)
        .err()
        .unwrap();
    assert!(error.contains("two-face catalog"), "{error}");

    let mut session = catalog();
    assert!(
        session
            .open_sized_section_pages(SECTIONED)
            .err()
            .unwrap()
            .contains("w:rFonts")
    );
    assert!(
        session
            .open_direct_font_pages(SECTIONED)
            .err()
            .unwrap()
            .contains("exactly one section")
    );
    for (bytes, expected) in [
        (
            include_bytes!("fixtures/physical-fixed-grid-table.docx").as_slice(),
            "unsupported w:tbl",
        ),
        (
            include_bytes!("fixtures/physical-decimal-lists.docx").as_slice(),
            "w:numPr",
        ),
        (
            include_bytes!("fixtures/physical-odd-page-section.docx").as_slice(),
            "unsupported section type",
        ),
    ] {
        let error = session.open_direct_font_section_pages(bytes).err().unwrap();
        assert!(error.contains(expected), "{error}");
    }

    let mut wrong_names = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        PRIMARY.to_vec(),
        "Wrong Alternate".into(),
        ALTERNATE.to_vec(),
        768,
    )
    .unwrap();
    let error = wrong_names
        .open_direct_font_section_pages(SECTIONED)
        .err()
        .unwrap();
    assert_eq!(
        error,
        "body block 2: unknown direct font \"Layout Alternate\""
    );

    let opened = session.open_direct_font_section_pages(SECTIONED).unwrap();
    let caret = opened
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    // The pinned primary covers the emoji but the selected alternate does not.
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "😀")
        .unwrap();
    let error = session
        .open_direct_font_section_pages(&edited)
        .err()
        .unwrap();
    assert_eq!(error, "paragraph 2: missing font glyph at scalar offset 2");
}
