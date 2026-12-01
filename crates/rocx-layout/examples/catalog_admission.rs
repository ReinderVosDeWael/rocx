//! Inventory native sectioned-layout admission of caller-selected DOCX artifacts.

use std::{env, error::Error, fs, io, path::PathBuf, process::ExitCode};

use rocx_layout::LayoutSession;
use serde_json::json;

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let mut args = env::args_os().skip(1).peekable();
    let require_supported = args.next_if(|arg| arg == "--require-supported").is_some();
    let usage = "usage: catalog_admission [--require-supported] FONT DOCX [DOCX ...]";
    let font = fs::read(args.next().ok_or(usage)?)?;
    let paths: Vec<_> = args.map(PathBuf::from).collect();
    if paths.is_empty() {
        return Err(usage.into());
    }

    let mut rejected = false;
    let report = paths
        .iter()
        .map(|path| {
            // Report each artifact on a fresh session; the audit is not a
            // cache-equivalence test and must not depend on input order.
            let mut session = LayoutSession::new(font.clone(), 768)?;
            let bytes = fs::read(path)?;
            let result = match session.open_sized_section_pages(&bytes) {
                Ok(pages) => json!({
                    "artifact": path,
                    "status": "supported",
                    "pages": pages.geometry().rows.len(),
                }),
                Err(diagnostic) => {
                    rejected = true;
                    json!({
                        "artifact": path,
                        "status": "rejected",
                        "diagnostic": diagnostic,
                    })
                }
            };
            Ok::<_, Box<dyn Error>>(result)
        })
        .collect::<Result<Vec<_>, _>>()?;
    serde_json::to_writer_pretty(io::stdout().lock(), &report)?;
    println!();
    Ok(if require_supported && rejected {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
