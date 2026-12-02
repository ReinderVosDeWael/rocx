//! Native reference for the standalone Firefox renderer qualification.
use std::{io, path::Path};

use rocx_layout::LayoutSession;
use rocx_render::{PagePainter, RenderError};
use serde_json::{Value, json};

fn diagnostic(error: RenderError) -> Value {
    json!({ "name": error.code(), "message": error.to_string() })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let font = std::fs::read(args.next().ok_or("expected FONT.ttf DOCX...")?)?;
    let mut session = LayoutSession::new(font.clone(), 768)?;
    let foreign = LayoutSession::new(font, 768)?;
    let mut painter = PagePainter::default();
    let mut reports = Vec::new();
    for file in args {
        let name = Path::new(&file)
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("expected a UTF-8 DOCX file name")?;
        let opened = session.open_sized_section_pages(&std::fs::read(&file)?)?;
        let snapshot = opened.geometry();
        let pages: Vec<_> = snapshot
            .rows
            .iter()
            .enumerate()
            .map(|(index, rows)| {
                let paint = match painter.paint_page_svg(&session, snapshot, index) {
                    Ok(svg) => json!({ "svg": svg }),
                    Err(error) => json!({ "error": diagnostic(error) }),
                };
                let metrics = snapshot.page_metrics(index).unwrap();
                let spec = metrics.spec;
                let rows: Vec<_> = rows
                    .iter()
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
                    "rows": rows,
                    "tableRows": snapshot.page_table_rows(index),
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
                painter.paint_page_svg(&session, snapshot, pages.len()).unwrap_err()
            ),
            "foreign": diagnostic(painter.paint_page_svg(&foreign, snapshot, 0).unwrap_err()),
        }));
    }
    assert!(!reports.is_empty(), "expected at least one DOCX");
    serde_json::to_writer(io::stdout().lock(), &reports)?;
    Ok(())
}
