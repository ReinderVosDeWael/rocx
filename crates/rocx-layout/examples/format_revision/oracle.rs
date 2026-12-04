use rocx_layout::{Affinity, LayoutSession, TextPoint};
use serde_json::{Value, json};

pub fn report() -> Value {
    let book = include_bytes!("../../tests/fonts/DejaVuSans-subset.ttf");
    let bold = include_bytes!("../../tests/fonts/DejaVuSans-Bold-subset.ttf");
    let mut session = LayoutSession::with_weight_pair(book.to_vec(), bold.to_vec()).unwrap();
    let sources = [
        include_bytes!("../../tests/fixtures/physical-format-revision-regular-tracked.docx")
            .as_slice(),
        include_bytes!("../../tests/fixtures/physical-format-revision-bold-tracked.docx")
            .as_slice(),
    ];
    let p = |offset| TextPoint {
        paragraph: 1,
        offset,
    };
    let cases = sources.map(|bytes| {
        let opened = session
            .open_weight_pair_format_revision_pages(bytes)
            .unwrap();
        let g = opened.geometry();
        let rows: Vec<_> = g
            .rows
            .iter()
            .map(|rows| {
                rows.iter()
                    .map(|r| (r, &g.layout.paragraphs[r.paragraph][r.line]))
                    .collect::<Vec<_>>()
            })
            .collect();
        let caret = g.caret_box(p(6), Affinity::Downstream).unwrap();
        let neighbor = g
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        json!({
            "rows": rows,
            "caret": caret,
            "hit": g.hit_test(caret.page, caret.x, caret.top),
            "selection": g.selection_rects(p(4), p(15)),
            "readOnly": opened.preview_replace(p(4), p(15), "!").unwrap_err(),
            "preview": opened.preview_insert(neighbor.page, neighbor.x, neighbor.top, "!").unwrap(),
        })
    });
    let plain_error = LayoutSession::new(book.to_vec(), 768)
        .unwrap()
        .open_weight_pair_format_revision_pages(sources[0])
        .err()
        .unwrap();
    json!({"cases": cases, "plainError": plain_error})
}
