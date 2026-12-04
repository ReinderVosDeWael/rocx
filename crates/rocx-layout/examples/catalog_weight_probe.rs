//! Report the first outcome for the actual catalogs in the pinned weight profiles.
use std::{env, fs, path::Path};

use rocx_layout::LayoutSession;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let case = args.next().ok_or("expected table|control and DOCX paths")?;
    let paths: Vec<_> = args.collect();
    if paths.is_empty() || (case != "table" && case != "control") {
        return Err("expected table|control and DOCX paths".into());
    }
    let book = include_bytes!("../tests/fonts/DejaVuSans-subset.ttf");
    let bold = include_bytes!("../tests/fonts/DejaVuSans-Bold-subset.ttf");
    for path in paths {
        let bytes = fs::read(&path)?;
        let mut session = LayoutSession::with_weight_pair(book.to_vec(), bold.to_vec())?;
        let outcome = if case == "table" {
            session.open_weight_pair_table_pages(&bytes)
        } else {
            session.open_weight_pair_section_pages(&bytes)
        };
        let message = match outcome {
            Ok(opened) => format!(
                "admitted: {} physical pages (not qualified)",
                opened.geometry().rows.len()
            ),
            Err(error) => error,
        };
        println!("{}: {message}", Path::new(&path).display());
    }
    Ok(())
}
