use std::env;
use std::path::Path;
use std::process::ExitCode;

use rocx_library::migration::import_legacy_library;

const USAGE: &str = "Usage: rocx-import-legacy-library <offline-library.sqlite3>\n\
                     ROCX_DATABASE_URL must point to an initialized, empty PostgreSQL library.";

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let Some(source) = args.next() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if args.next().is_some() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    if source == "--help" || source == "-h" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match import_legacy_library(
        Path::new(&source),
        &env::var("ROCX_DATABASE_URL").unwrap_or_default(),
    ) {
        Ok(counts) => {
            println!(
                "Imported {} blobs, {} documents, {} revisions.",
                counts.blobs, counts.documents, counts.revisions,
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Import refused: {error}");
            ExitCode::FAILURE
        }
    }
}
