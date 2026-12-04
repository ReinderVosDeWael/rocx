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
fn catalog_multi_override_projection_stays_guarded() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let bytes = include_bytes!("fixtures/physical-catalog-numbering-deep.docx");
    let error = session.open_sized_section_pages(bytes).err().unwrap();
    assert!(
        error.contains("expected at most one concrete override"),
        "{error}"
    );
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
