//! Matching Rust/Python/JavaScript visual inspection catalog. See examples/ALL_FEATURES.md.
//! Bold cell samples remain authored coverage; the separate pinned layout profile
//! is qualified by the weighted_table example against fixed-grid cell fixtures.
//! The deep_decimal_lists layout controls are separate from the mixed-format and style-linked lists authored here.
//! Point, overlapping and guarded cross-paragraph bookmarks have dedicated layout controls.
//! Crossing paragraph-local comment anchors have separate read-only story controls.
//! Direct external links have separate layout controls for a standalone line break or explicit left tab.
//! Picture-only links use a separate drawing control, not the mixed catalog link.
//! Default and variant header/footer link controls exercise owner-local relationship identity.
//! Overlapping cross-paragraph comment anchors have separate layout controls.
//! Nested simple and complex field caches have separate locked RGB layout controls.
//! Standalone stacked-fraction controls are separate from the catalog's mixed inline math.
//! Locked bare REF caches have their own layout controls; they do not evaluate field instructions.
//! The standalone uncompressed BMP layout fixture does not qualify the catalog's picture transforms.
//! The baseline TIFF layout fixture preserves package bytes separately from browser paint.
//! Direct crop layout uses isolated source-rectangle controls, not the catalog's combined transforms.
//! Axis-only flip controls keep source media and drawing geometry unchanged.
//! The solid textless ellipse layout fixture does not qualify the outlined shape gallery.
//! Direct bold format-revision layout uses separate tracked/current-weight controls.
//! Saved metadata fields and locked page fields in margin stories have dedicated layout controls.
//! The settings-only default-tab controls do not qualify mixed or inherited tab lists.
//! Includes labeled DrawingML shape text styling and its omission boundaries.
//! The shape gallery also requests italic text and a Latin typeface explicitly.
//! Standalone inline and floating text boxes use a direct DrawingML text shape.
//! Includes one labeled workbook-free inline column chart.
//! Standalone column chart layout is qualified separately from the catalog.
//! Guarded labeled rectangle and ellipse layout is tested separately.
//! Formatted inline and page-relative DrawingML text boxes have separate controls.
//! The catalog's linked heading styles go beyond the guarded numbering layout controls.
//! Single-level concrete numbering replacements also have a standalone layout control.
//! The catalog bullet owner, shared instance and alias have a derived layout projection.
//! The style-owned catalog replacement has a projection with equivalent numbering and ASCII body text.
//! Independent controls isolate physical label alignment from the body tab.
//! The experimental `LayoutSession::with_numbering_oblique` projects the catalog's effective italic label.
//! Independent numbered cell controls expose read-only labels through `page_table_rows`.
//! Numbered margin-story controls expose read-only labels through `page_story`.
//! Includes a labeled stacked Office Math fraction between text runs.
//! The template-edit sample uses an unsigned template and labels the signature policy.
//! The template-edit sample also updates string and boolean custom document properties.
//! The catalog labels the mandatory namespace policy for edited template parts.
//! A separate edited catalog demonstrates section and inline readback, a batched alignment patch and anchored table insertion.
//! Labeled direct runs and a hyperlink are inspected through snapshot-scoped addresses.
//! The inserted table demonstrates distinct run anchors across physical cells.
//! Separate labeled header/footer artifacts inspect inherited stories and shared inline anchors, and combine
//! alignment, a table insertion, and either shared or section-local image editing.
//! Document properties also include the company and manager.
//! Includes chainable authoring builders and omitted/true/false formatting.
//! Demonstrates two concrete lists sharing an authored abstract numbering ID and separate formatting, paragraph style links, and an inherited numbering style.
//! Shows an inline image with crop, rotation and flipping, plus floating-picture wrap sides, distances, alignment, reference frames, placement flags and a wrapping polygon.
//! Square right-angle rotations have separate layout controls; the combined catalog image is not qualified for layout.
//! Shows inline rectangles, ellipses with outlines and DrawingML shape text.
//! Labels inline, block, row and cell controls, explicit IDs, plain text, a drop-down list and a tag-targeted template edit.
//! Shows tracked text insertions, deletions and paired moves with review metadata and tracking settings and template acceptance of text and moves.
//! Labels independent footnote and endnote numbering formats, defaults and placement.
//! Labels document-wide mirror margins and top gutter requests.
//! Includes contextual paragraph spacing and mirrored-indent controls.
//! Shows section line-number restart modes and paragraph suppression, plus header/footer edge distances and physical page borders, placement options and document grids with paragraph and run snapping.
//! Includes the native counterpart of the named JavaScript report, also used for legacy API parity.
#[path = "showcase/mod.rs"]
mod showcase;

fn main() -> rocx::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(std::ffi::OsStr::new("--guarded-bold")) {
        use rocx::editor::{BodyBlock, GuardedFormatEdit, ImportedDocument};
        let source = args.next().expect("--guarded-bold INPUT.docx OUTPUT.docx");
        let output = args.next().expect("--guarded-bold INPUT.docx OUTPUT.docx");
        let document = ImportedDocument::open(&std::fs::read(source)?)?;
        let Some(BodyBlock::Paragraph(paragraph)) = document.body().first() else {
            return Err(rocx::Error::Validation(
                "expected guarded formatting fixture".into(),
            ));
        };
        let guard = document.guarded_formatting()?;
        if let Some(bytes) =
            guard.preview(&paragraph.anchor, 1, 5, GuardedFormatEdit::Bold(true))?
        {
            std::fs::write(output, bytes)?;
        }
        return Ok(());
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--text-copy")) {
        // Companion sample: deliberately rebuild a new DOCX without anchors.
        let source = args.next().expect("--text-copy INPUT.docx OUTPUT.docx");
        let output = args.next().expect("--text-copy INPUT.docx OUTPUT.docx");
        let model = rocx::editor_demo::open_docx(&std::fs::read(source)?)?;
        std::fs::write(output, rocx::editor_demo::export_docx(&model)?)?;
        return Ok(());
    }
    let output = first.unwrap_or("examples/all_features-rust.docx".into());
    futures::executor::block_on(showcase::generate(std::path::Path::new(&output)))
}
