use rocx_layout::{Affinity, LayoutSession, StoryKind, TextPoint};
use serde_json::{Value, json};

pub fn report() -> Value {
    let book = include_bytes!("../../tests/fonts/DejaVuSans-subset.ttf");
    let heavy = include_bytes!("../../tests/fonts/DejaVuSans-Bold-subset.ttf");
    let mut session = LayoutSession::with_weight_pair(book.to_vec(), heavy.to_vec()).unwrap();
    let sources = [
        include_bytes!("../../tests/fixtures/physical-weight-cell-regular.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-off.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-bold.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-centered.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-look.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-direct-margins.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-inherited-margins.docx")
            .as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-kept-rows.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-omitted-rows.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-next-page.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-stories.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-spaced-kept.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-english.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-theme.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-header-spacing-plain.docx")
            .as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-header-spacing-spaced.docx")
            .as_slice(),
    ];
    let cases: Vec<_> = sources
        .into_iter()
        .map(|source| {
            let opened = session.open_weight_pair_table_pages(source).unwrap();
            let g = opened.geometry();
            let tables: Vec<_> = (0..g.rows.len())
                .map(|page| g.page_table_rows(page).unwrap())
                .collect();
            let neighbor_paragraph = g.layout.paragraphs.len() - 1;
            let neighbor = g.caret_box(TextPoint { paragraph: neighbor_paragraph, offset: 2 }, Affinity::Downstream).unwrap();
            let page = tables.iter().position(|rows| !rows.is_empty()).unwrap();
            let line = &tables[page][0].cells[0].rows[0];
            let cell_probe = (page, line.x, line.top);
            assert_eq!(g.hit_test(cell_probe.0, cell_probe.1, cell_probe.2), None);
            json!({
                "tables": tables,
                "reuse": g.layout.reuse,
                "neighbor": neighbor,
                "neighborParagraph": neighbor_paragraph,
                "pages": (0..g.rows.len()).map(|page| g.page_metrics(page).unwrap().spec.width).collect::<Vec<_>>(),
                "stories": (0..g.rows.len()).map(|page| [StoryKind::Header, StoryKind::Footer].map(|kind| {
                    g.page_story(page, kind).map(|story| {
                        let row = &story.rows[0];
                        assert_eq!(g.hit_test(page, row.x, row.top), None);
                        json!({"partName": story.part_name, "inherited": story.inherited,
                            "probe": [row.x, row.top], "rows": story.rows})
                    })
                })).collect::<Vec<_>>(),
                "first": g.caret_box(TextPoint { paragraph: 0, offset: 2 }, Affinity::Downstream).unwrap(),
                "cellProbe": cell_probe,
                "preview": opened.preview_insert(neighbor.page, neighbor.x, neighbor.top, "!").unwrap(),
            })
        })
        .collect();
    let plain_error = LayoutSession::new(book.to_vec(), 768)
        .unwrap()
        .open_weight_pair_table_pages(sources[2])
        .err()
        .unwrap();
    let legacy_error = session.open_sized_section_pages(sources[2]).err().unwrap();
    let story_face_error = session
        .open_weight_pair_table_pages(include_bytes!(
            "../../tests/fixtures/physical-weight-cell-stories-wrong-face.docx"
        ))
        .err()
        .unwrap();
    let split_spacing_error = session
        .open_weight_pair_table_pages(include_bytes!(
            "../../tests/fixtures/physical-weight-cell-spaced-omitted.docx"
        ))
        .err()
        .unwrap();
    let theme_error = session
        .open_weight_pair_table_pages(include_bytes!(
            "../../tests/fixtures/physical-weight-cell-theme-wrong-face.docx"
        ))
        .err()
        .unwrap();
    let spacing_errors = [
        include_bytes!("../../tests/fixtures/physical-weight-cell-header-spacing-narrow.docx")
            .as_slice(),
        include_bytes!("../../tests/fixtures/physical-weight-cell-header-spacing-footer.docx")
            .as_slice(),
    ]
    .map(|bytes| session.open_weight_pair_table_pages(bytes).err().unwrap());
    json!({"cases": cases, "plainError": plain_error, "legacyError": legacy_error,
        "storyFaceError": story_face_error, "splitSpacingError": split_spacing_error,
        "themeError": theme_error, "headerSpacingErrors": spacing_errors})
}
