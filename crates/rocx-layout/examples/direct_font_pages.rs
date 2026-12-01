use rocx_layout::{Affinity, LayoutSession, TextPoint};
use std::{fs, io, io::Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let usage = "usage: direct_font_pages PRIMARY ALTERNATE INPUT [--edit|--inherited-edit]";
    let primary = fs::read(args.next().ok_or(usage)?)?;
    let alternate = fs::read(args.next().ok_or(usage)?)?;
    let input = fs::read(args.next().ok_or(usage)?)?;
    let edit = match args.next() {
        None => None,
        Some(mode) if mode == "--edit" && args.next().is_none() => Some(2),
        Some(mode) if mode == "--inherited-edit" && args.next().is_none() => Some(1),
        _ => return Err(usage.into()),
    };
    let mut session = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        primary,
        "Layout Alternate".into(),
        alternate,
        768,
    )?;
    let opened = session.open_direct_font_pages(&input)?;
    let geometry = opened.geometry();
    if let Some(paragraph) = edit {
        let caret = geometry
            .caret_box(
                TextPoint {
                    paragraph,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .ok_or("expected the fixture's selected caret")?;
        io::stdout()
            .lock()
            .write_all(&opened.preview_insert(caret.page, caret.x, caret.top, "!")?)?;
    } else {
        let pages: Vec<_> = geometry
            .rows
            .iter()
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        (
                            row,
                            &geometry.layout.paragraphs[row.paragraph][row.line],
                            geometry.paragraph_font_slot(row.paragraph),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        serde_json::to_writer(io::stdout().lock(), &pages)?;
    }
    Ok(())
}
