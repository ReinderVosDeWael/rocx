//! Export the independent working-text test trace using the native draft API.
use std::io::{self, Write};

use rocx_layout::{Affinity, LayoutSession, TextPoint};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let usage = "usage: working_text FONT INPUT";
    let font = std::fs::read(args.next().ok_or(usage)?)?;
    let input = std::fs::read(args.next().ok_or(usage)?)?;
    if args.next().is_some() {
        return Err(usage.into());
    }
    let mut session = LayoutSession::new(font, 768)?;
    let mut draft = session.open_working_pages(&input, 0)?;
    for (start, end, replacement) in [(4, 4, " small words"), (1, 3, "o\u{301}"), (16, 17, "")] {
        let position = |offset| {
            draft
                .geometry()
                .visual_position(
                    TextPoint {
                        paragraph: 0,
                        offset,
                    },
                    Affinity::Downstream,
                    None,
                )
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
