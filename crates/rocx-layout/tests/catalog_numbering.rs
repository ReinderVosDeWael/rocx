use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn the_catalogs_owner_shared_instance_and_alias_use_the_default_bullet_tab() {
    for (source, tab_pt) in [
        (
            include_bytes!("fixtures/physical-catalog-numbering-bullets.docx").as_slice(),
            36,
        ),
        (
            include_bytes!("fixtures/physical-catalog-numbering-bullets-tab-480.docx").as_slice(),
            24,
        ),
    ] {
        check_bullet_tab(source, tab_pt);
    }
}

fn check_bullet_tab(source: &[u8], tab_pt: i32) {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let opened = session.open_sized_section_pages(source).unwrap();
    let g = opened.geometry();
    let mut seen = Vec::new();
    let mut continued = false;
    for (page, rows) in g.rows.iter().enumerate() {
        let labels = g.page_list_labels(page).unwrap();
        for label in labels {
            let caret = g
                .caret_box(
                    TextPoint {
                        paragraph: label.paragraph,
                        offset: 0,
                    },
                    Affinity::Downstream,
                )
                .unwrap();
            assert_eq!(caret.page, page);
            assert_eq!((label.x, caret.x), (10 * 64, (10 + tab_pt) * 64));
            assert_eq!(g.hit_test(page, label.x, caret.top), None);
            assert_eq!(label.text, "•");
            seen.push(label.paragraph);
        }
        for row in rows.iter().filter(|row| row.line > 0) {
            assert_eq!(row.x, 10 * 64);
            continued = true;
        }
    }
    assert_eq!(seen, [0, 1, 2]);
    assert!(continued, "shared instance should exercise a continuation");
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 5,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let next = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(
        (0..next.geometry().rows.len())
            .map(|page| next.geometry().page_list_labels(page).unwrap().len())
            .sum::<usize>(),
        3
    );
}

#[test]
fn catalog_deep_label_formatting_stays_guarded() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let bytes = include_bytes!("fixtures/physical-catalog-numbering-deep.docx");
    let error = session.open_sized_section_pages(bytes).err().unwrap();
    assert!(
        error.contains("italic numbering requires the pinned Book/Oblique pair"),
        "{error}"
    );
}

#[test]
fn the_exact_catalog_numbering_paints_only_the_effective_root_in_oblique() {
    let book = include_bytes!("fonts/DejaVuSans-subset.ttf");
    let oblique = include_bytes!("fonts/DejaVuSans-Oblique-subset.ttf");
    assert!(LayoutSession::with_numbering_oblique(book.to_vec(), book.to_vec()).is_err());
    let mut session =
        LayoutSession::with_numbering_oblique(book.to_vec(), oblique.to_vec()).unwrap();
    let wide = include_bytes!("fixtures/physical-catalog-numbering-deep-wide.docx");
    let opened = session.open_sized_section_pages(wide).unwrap();
    let g = opened.geometry();
    let labels: Vec<_> = (0..g.rows.len())
        .flat_map(|page| g.page_list_labels(page).unwrap())
        .collect();
    assert_eq!(
        labels
            .iter()
            .map(|label| label.text.as_str())
            .collect::<Vec<_>>(),
        ["g)", "(4)", "1.", "1.", "1.", "1.", "1.", "1.", "0."]
    );
    for label in labels {
        assert!(
            label
                .glyphs
                .iter()
                .all(|glyph| glyph.font_slot == u8::from(label.paragraph == 0))
        );
        let point = TextPoint {
            paragraph: label.paragraph,
            offset: 0,
        };
        let caret = g.caret_box(point, Affinity::Downstream).unwrap();
        assert!(g.hit_test(caret.page, label.x, caret.top).is_none());
        assert_eq!(
            g.hit_test(caret.page, caret.x, caret.top),
            Some((point.paragraph, 0))
        );
    }
    assert!(
        g.layout
            .paragraphs
            .iter()
            .flat_map(|lines| lines.iter())
            .flat_map(|line| line.glyphs.iter())
            .all(|glyph| glyph.font_slot == 0)
    );
    let narrow = include_bytes!("fixtures/physical-catalog-numbering-deep.docx");
    let error = session.open_sized_section_pages(narrow).err().unwrap();
    assert!(
        error.contains("list label extends outside the page"),
        "{error}"
    );
}

#[test]
fn the_indent_only_control_reaches_all_nine_layout_levels() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let opened = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-catalog-numbering-deep-wide-unstyled.docx",
        ))
        .unwrap();
    let g = opened.geometry();
    let labels: Vec<_> = (0..g.rows.len())
        .flat_map(|page| g.page_list_labels(page).unwrap())
        .map(|label| label.text.as_str())
        .collect();
    assert_eq!(
        labels,
        ["g)", "(4)", "1.", "1.", "1.", "1.", "1.", "1.", "0."]
    );
    let first = |paragraph| {
        g.caret_box(
            TextPoint {
                paragraph,
                offset: 0,
            },
            Affinity::Downstream,
        )
        .unwrap()
    };
    assert_eq!(first(0).x, 56 * 64 + 244);
    assert!(first(1).x > 20 * 64 && first(1).x < 56 * 64);
    assert_eq!(first(2).x, 56 * 64);
    let mut continuations = g
        .rows
        .iter()
        .flat_map(|rows| rows.iter())
        .filter(|row| row.paragraph == 0 && row.line > 0)
        .peekable();
    assert!(continuations.peek().is_some());
    assert!(continuations.all(|row| row.x == 56 * 64));
}

#[test]
fn the_catalogs_style_owned_replacement_paints_its_parenthesized_roman_start() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let original = include_bytes!("fixtures/physical-catalog-numbering-replacement.docx");
    let unavailable = session.open_sized_section_pages(original).err().unwrap();
    assert!(
        unavailable.contains("unsupported text character U+1F4DD"),
        "{unavailable}"
    );
    let source = include_bytes!("fixtures/physical-catalog-numbering-replacement-ascii.docx");
    let opened = session.open_sized_section_pages(source).unwrap();
    let geometry = opened.geometry();
    let [label] = geometry.page_list_labels(0).unwrap() else {
        panic!("expected a single concrete replacement");
    };
    assert_eq!(
        (label.paragraph, label.text.as_str(), label.x),
        (0, "(vi)", 10 * 64)
    );
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 0,
                offset: 0,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(caret.x, 46 * 64);
    assert_eq!(geometry.hit_test(0, label.x, caret.top), None);
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    assert_eq!(
        geometry.page_list_labels(0),
        session
            .open_sized_section_pages(&edited)
            .unwrap()
            .geometry()
            .page_list_labels(0)
    );
}
