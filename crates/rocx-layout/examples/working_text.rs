//! Export the independent working-text test trace using the native draft API.
use std::io::{self, Write};

use rocx_layout::{Affinity, LayoutSession, TextPoint};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let usage = "usage: working_text FONT INPUT [--sized]";
    let font = std::fs::read(args.next().ok_or(usage)?)?;
    let input = std::fs::read(args.next().ok_or(usage)?)?;
    let sized = match args.next() {
        None => false,
        Some(mode) if mode == "--sized" && args.next().is_none() => true,
        _ => return Err(usage.into()),
    };
    let mut session = LayoutSession::new(font, 768)?;
    let (paragraph, mut draft, trace): (_, _, &[(u32, u32, &str)]) = if sized {
        (
            2,
            session.open_sized_working_pages(&input, 2)?,
            &[(13, 13, " well")],
        )
    } else {
        (
            0,
            session.open_working_pages(&input, 0)?,
            &[(4, 4, " small words"), (1, 3, "o\u{301}"), (16, 17, "")],
        )
    };
    for &(start, end, replacement) in trace {
        let position = |offset| {
            draft
                .geometry()
                .visual_position(TextPoint { paragraph, offset }, Affinity::Downstream, None)
                .ok_or("invalid fixture caret")
        };
        let (anchor, focus) = (position(start)?, position(end)?);
        draft
            .apply(&mut session, &anchor, &focus, replacement)?
            .ok_or("unexpected no-op")?;
    }
    io::stdout()
        .lock()
        .write_all(&draft.export_docx(draft.geometry())?)?;
    Ok(())
}
