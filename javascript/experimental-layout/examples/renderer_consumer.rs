//! Native reference for the standalone Firefox renderer qualification.
use std::{io, path::Path};

use rocx_layout::{LayoutSession, Row, StoryKind};
use rocx_render::{PagePainter, RenderError};
use serde_json::{Value, json};

fn diagnostic(error: RenderError) -> Value {
    json!({ "name": error.code(), "message": error.to_string() })
}

fn row_words(rows: &[Row]) -> Vec<i32> {
    rows.iter()
        .flat_map(|row| {
            [
                row.paragraph as i32,
                row.line as i32,
                row.x,
                row.top,
                row.baseline,
                row.bottom,
            ]
        })
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let font = std::fs::read(args.next().ok_or("expected FONT.ttf DOCX...")?)?;
    let mut weighted = None;
    let mut oblique = None;
    let mut session = LayoutSession::new(font.clone(), 768)?;
    let foreign = LayoutSession::new(font, 768)?;
    let mut painter = PagePainter::default();
    let mut reports = Vec::new();
    for file in args {
        let name = Path::new(&file)
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("expected a UTF-8 DOCX file name")?;
        let bytes = std::fs::read(&file)?;
        let weighted_table = name.starts_with("physical-weight-cell-");
        let format_revision = name.starts_with("physical-format-revision-");
        let (session, opened) =
            if weighted_table || format_revision || name.starts_with("physical-locked-weight-") {
                let bold = include_bytes!(
                    "../../../crates/rocx-layout/tests/fonts/DejaVuSans-Bold-subset.ttf"
                );
                let book =
                    include_bytes!("../../../crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf");
                if weighted.is_none() {
                    weighted = Some(LayoutSession::with_weight_pair(
                        book.to_vec(),
                        bold.to_vec(),
                    )?);
                }
                let session = weighted.as_mut().unwrap();
                let opened = if weighted_table {
                    session.open_weight_pair_table_pages(&bytes)?
                } else if format_revision {
                    session.open_weight_pair_format_revision_pages(&bytes)?
                } else {
                    session.open_weight_pair_section_pages(&bytes)?
                };
                (session, opened)
            } else if name == "physical-catalog-numbering-deep-wide.docx" {
                let book =
                    include_bytes!("../../../crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf");
                let italic = include_bytes!(
                    "../../../crates/rocx-layout/tests/fonts/DejaVuSans-Oblique-subset.ttf"
                );
                let engine = oblique.insert(LayoutSession::with_numbering_oblique(
                    book.to_vec(),
                    italic.to_vec(),
                )?);
                let opened = engine.open_sized_section_pages(&bytes)?;
                (engine, opened)
            } else {
                let opened = session.open_sized_section_pages(&bytes)?;
                (&mut session, opened)
            };
        let snapshot = opened.geometry();
        let pages: Vec<_> = snapshot
            .rows
            .iter()
            .enumerate()
            .map(|(index, rows)| {
                let paint = match painter.paint_page_svg(session, snapshot, index) {
                    Ok(svg) => json!({ "svg": svg }),
                    Err(error) => json!({ "error": diagnostic(error) }),
                };
                let metrics = snapshot.page_metrics(index).unwrap();
                let spec = metrics.spec;
                let stories = [StoryKind::Header, StoryKind::Footer].map(|kind| {
                    snapshot.page_story(index, kind).map(|story| {
                        json!({
                            "partName": story.part_name,
                            "inherited": story.inherited,
                            "rows": row_words(&story.rows),
                            "glyphColors": story.glyph_colors,
                        })
                    })
                });
                let labels: Vec<_> = snapshot
                    .page_list_labels(index)
                    .unwrap()
                    .iter()
                    .map(|label| (label.paragraph, &label.text, label.x, label.baseline))
                    .collect();
                json!({
                    "metrics": {
                        "section": metrics.section,
                        "spec": {
                            "width": spec.width, "height": spec.height,
                            "left": spec.left, "right": spec.right,
                            "top": spec.top, "bottom": spec.bottom,
                            "spaceBefore": spec.space_before, "spaceAfter": spec.space_after,
                        },
                    },
                    "rows": row_words(rows),
                    "stories": stories,
                    "listLabels": labels,
                    "tableRows": snapshot.page_table_rows(index),
                    "ellipses": snapshot.page_ellipses(index),
                    "fractions": snapshot.page_fractions(index),
                    "charts": snapshot.page_charts(index),
                    "labeledShapes": snapshot.page_labeled_shapes(index),
                    "textBoxes": snapshot.page_text_boxes(index),
                    "links": snapshot.page_links(index),
                    "parityBlank": snapshot.is_parity_blank(index),
                    "paint": paint,
                })
            })
            .collect();
        reports.push(json!({
            "file": name,
            "pages": pages,
            "outOfRange": diagnostic(
                painter.paint_page_svg(session, snapshot, pages.len()).unwrap_err()
            ),
            "foreign": diagnostic(painter.paint_page_svg(&foreign, snapshot, 0).unwrap_err()),
        }));
    }
    assert!(!reports.is_empty(), "expected at least one DOCX");
    serde_json::to_writer(io::stdout().lock(), &reports)?;
    Ok(())
}
