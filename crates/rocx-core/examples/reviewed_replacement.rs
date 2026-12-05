//! Apply one already reviewed replacement offline; review itself is out of scope.
//!
//! From the repository root:
//! ```sh
//! cargo run --locked -p rocx --example reviewed_replacement -- \
//!   input.docx output.docx "$reviewed_sha256" 0 2 5 'old' 'new'
//! ```
//! The SHA-256 is the hex digest of the exact DOCX bytes used during review.
//! `0` is the original zero-based body block index (tables count as blocks).
//! `2 5` selects `[2, 5)` in Unicode scalars, not bytes or UTF-16 units.
//! Only eligible direct body paragraphs are accepted. No searching or rebasing.
//! Output must not exist. An empty replacement argument deletes the selection.

use rocx::editor::{BodyBlock, EditBatch, ImportedDocument, TextRangeEdit};
use sha2::{Digest, Sha256};
use std::error::Error;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

fn apply_reviewed_replacement() -> Result<(), Box<dyn Error>> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let [input, output, digest, block, start, end, old, replacement] = args.as_slice() else {
        return Err("usage: reviewed_replacement INPUT OUTPUT SHA256 BODY_INDEX START END EXPECTED_OLD REPLACEMENT".into());
    };
    let input = Path::new(input);
    let output = Path::new(output);
    let digest = digest.to_str().ok_or("invalid source SHA-256")?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("source SHA-256 must be 64 hex digits".into());
    }
    let block = block
        .to_str()
        .ok_or("invalid body index")?
        .parse::<usize>()?;
    let start = start
        .to_str()
        .ok_or("invalid range start")?
        .parse::<usize>()?;
    let end = end.to_str().ok_or("invalid range end")?.parse::<usize>()?;
    let old = old.to_str().ok_or("expected old text is not UTF-8")?;
    let replacement = replacement.to_str().ok_or("replacement is not UTF-8")?;

    // Hash and open the same immutable bytes, not two reads of the input path.
    let source = fs::read(input)?;
    if !digest.eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(&source))) {
        return Err("source SHA-256 mismatch; review the current source again".into());
    }
    let doc = ImportedDocument::open(&source)?;
    let Some(BodyBlock::Paragraph(paragraph)) = doc.body().get(block) else {
        return Err("body index must identify a direct body paragraph".into());
    };
    let invalid_range = "invalid original scalar range";
    if start >= end {
        return Err(invalid_range.into());
    }
    let mut offsets = paragraph
        .text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([paragraph.text.len()]);
    let from = offsets.nth(start).ok_or(invalid_range)?;
    let to = offsets.nth(end - start - 1).ok_or(invalid_range)?;
    if &paragraph.text[from..to] != old {
        return Err("expected old text does not match the original scalar range".into());
    }

    // The public transaction checks the actual XML and protected boundaries;
    // matching the paragraph's text projection is not proof of eligibility.
    let bytes = doc
        .preview_edits(EditBatch {
            ranges: &[TextRangeEdit {
                target: paragraph.anchor.clone(),
                start,
                end,
                text: replacement.to_owned(),
            }],
            ..EditBatch::default()
        })?
        .to_docx()?;
    // Exclusive creation also rejects aliases such as existing hard links or
    // symlinks, without an existence-check race.
    File::create_new(output)
        .map_err(|error| format!("cannot create output: {error}"))?
        .write_all(&bytes)?;
    Ok(())
}

fn main() -> ExitCode {
    match apply_reviewed_replacement() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("reviewed_replacement: {error}");
            ExitCode::FAILURE
        }
    }
}
