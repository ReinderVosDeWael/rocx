use rocx_layout::{Affinity, LayoutSession, TextPoint};
use serde_json::{Value, json};

pub fn report() -> Value {
    let book = include_bytes!("../../tests/fonts/DejaVuSans-subset.ttf");
    let heavy = include_bytes!("../../tests/fonts/DejaVuSans-Bold-subset.ttf");
    let mut session = LayoutSession::with_weight_pair(book.to_vec(), heavy.to_vec()).unwrap();
    let sources = [
        include_bytes!("../../tests/fixtures/physical-locked-weight-regular.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-off.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-bold.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-narrow.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-terminal.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-final-text.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-tracked-text.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-moved-text.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-spaced-text.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-metadata-text.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-english-text.docx").as_slice(),
        include_bytes!("../../tests/fixtures/physical-locked-weight-theme-text.docx").as_slice(),
    ];
    let at = |paragraph, offset| TextPoint { paragraph, offset };
    let cases: Vec<_> = sources
        .into_iter()
        .enumerate()
        .map(|(index, source)| {
            let opened = session.open_weight_pair_section_pages(source).unwrap();
            let g = opened.geometry();
            let probes: Vec<_> = [4, 5, 6, 7, 8]
                .into_iter()
                .filter(|&offset| index < 4 || offset <= 7)
                .flat_map(|offset| {
                    [Affinity::Upstream, Affinity::Downstream]
                        .map(|affinity| (at(0, offset), affinity))
                })
                .map(|(point, affinity)| {
                    let caret = g.caret_box(point, affinity).unwrap();
                    json!([
                        point.offset,
                        affinity,
                        caret,
                        g.hit_test(caret.page, caret.x, caret.top)
                    ])
                })
                .collect();
            let rows: Vec<_> = g
                .rows
                .iter()
                .map(|rows| {
                    rows.iter()
                        .map(|row| (row, &g.layout.paragraphs[row.paragraph][row.line]))
                        .collect::<Vec<_>>()
                })
                .collect();
            let edit_paragraph = g.layout.paragraphs.len() - 1;
            let edit = g.caret_box(at(edit_paragraph, 2), Affinity::Downstream).unwrap();
            let selection_end = if index >= 4 { 7 } else { 9 };
            let revision = (index >= 6).then(|| {
                let caret = g.caret_box(at(1, 6), Affinity::Downstream).unwrap();
                json!({
                    "caret": caret,
                    "hit": g.hit_test(caret.page, caret.x, caret.top).unwrap(),
                    "error": opened.preview_insert(caret.page, caret.x, caret.top, "!").unwrap_err(),
                })
            });
            json!({
                "rows": rows,
                "probes": probes,
                "reuse": g.layout.reuse,
                "slot": g.paragraph_font_slot(0),
                "regions": g.selection_rects(at(0, 2), at(0, selection_end)),
                "readOnly": opened.preview_replace(at(0, 2), at(0, selection_end), "!").unwrap_err(),
                "controlEnd": selection_end,
                "editParagraph": edit_paragraph,
                "revision": revision,
                "preview": opened.preview_insert(edit.page, edit.x, edit.top, "!").unwrap(),
            })
        })
        .collect();
    let missing_family = session
        .open_weight_pair_section_pages(include_bytes!(
            "../../tests/fixtures/physical-inline-locked-text-control-bold.docx"
        ))
        .err()
        .unwrap();
    let bad_pair = LayoutSession::with_weight_pair(heavy.to_vec(), book.to_vec())
        .err()
        .unwrap();
    let wrong_theme = session
        .open_weight_pair_section_pages(include_bytes!(
            "../../tests/fixtures/physical-locked-weight-theme-wrong-face.docx"
        ))
        .err()
        .unwrap();
    json!({"cases": cases, "missingFamily": missing_family, "badPair": bad_pair, "wrongTheme": wrong_theme})
}
