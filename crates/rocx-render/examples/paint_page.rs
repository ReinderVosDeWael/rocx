//! Open a DOCX with the size-aware section layout profile, then paint a page.
use std::io::{self, Write};

use rocx_layout::LayoutSession;
use rocx_render::PagePainter;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let usage = "usage: paint_page FONT.ttf INPUT.docx [zero-based page index]";
    let font = std::fs::read(args.next().ok_or(usage)?)?;
    let docx = std::fs::read(args.next().ok_or(usage)?)?;
    let page = match args.next() {
        Some(s) => s.into_string().map_err(|_| usage)?.parse()?,
        None => 0,
    };
    if args.next().is_some() {
        return Err(usage.into());
    }
    let mut layout = LayoutSession::new(font, 12 * 64)?;
    let opened = layout.open_sized_section_pages(&docx)?;
    let svg = PagePainter::default().paint_page_svg(&layout, opened.geometry(), page)?;
    io::stdout().lock().write_all(svg.as_bytes())?;
    Ok(())
}
