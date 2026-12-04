# Experimental physical-page painter

`rocx-render` is an unpublished pure Rust consumer of `rocx-layout`.
`PagePainter::paint_page_svg(&mut self, &LayoutSession, &PhysicalSnapshot,
page_index)` returns `Result<String, RenderError>`. The session must be the
one that produced the existing snapshot; the page index is zero-based.
The checkout-only browser Wasm adapter exposes the same operation as
`session.paintPageSvg(snapshot, pageIndex)`.

The SVG has white paper and black body ink with the snapshot's direct RGB
overrides, solid underlines, mixed glyph sizes and resolved per-paragraph
faces. Page width and height are in points; the viewBox and positioned
baselines are in 1/64 point.
An outline uses its own face's units per em, with y flipped at its baseline.
Glyph ink uses local path definitions; there are no font, text, or external
resource dependencies. Blank physical sheets and empty outlines such as
spaces paint no ink. A painter can reuse its unscaled outlines across pages
and revisions of the same face; `clear_cache` releases its cache.

This slice accepts static TrueType outline faces at index zero. Other face
formats and any face advertising color/bitmap/SVG glyphs are unsupported.
The painter draws supported solid and dashed section borders in their
page-local bands, before or after the body according to layout's paint order.
Embedded PNG, JPEG, guarded static GIF, and guarded uncompressed BMP use
the original bytes and declared placement and extent. Identical package
parts share one data URI per sheet;
the renderer does not fetch media or derive geometry from the pixels.
Missing embedded bytes report `MissingImage`.
A guarded baseline TIFF paints through its BMP derivative without
replacing the source package bytes.
Direct source crops clip inside the declared picture viewport without
changing the shared image resource.
Standalone solid inline ellipses use layout's bounding rectangle and fill
as separate vector ink, without an image resource.
The painter uses layout's selected header and footer, including inherited
variants, and draws generated column separators and list labels from
physical coordinates without adding source offsets.
Guarded `NextPage` line numbers use a separate gutter ink group, with
no change to body ink or geometry.
Footnote markers and note stories use their separate layout geometry,
including stacked notes and notes that move to another sheet with
their references. Fixed-grid table fragments paint black cell glyphs
after list labels and before images, matching the browser reference
painter. Continued rows paint only their placed lines, repeated headers
paint once per placed copy, and vertical-merge continuations add no ink.
Tables add neither grid/fill paint nor body text offsets.
Supported hyperlink runs paint as ordinary body glyphs, with no implicit
link styling. The SVG does not contain targets, anchors, or link region
markings. Hosts can use layout's `page_links` / `pageLinks` to draw their
own inert markings separately. The renderer does not open DOCX files,
shape, wrap, edit, or calculate selection and caret overlays.

From the repository root, draw page two of the independent fixture (the
example opens the file before invoking the painter):

```sh
cargo run --locked --quiet -p rocx-render --example paint_page -- \
  crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf \
  crates/rocx-layout/tests/fixtures/physical-next-page-sections.docx 1 > page-two.svg
cargo test --locked -p rocx-render --all-targets
```

`physical-renderer-mixed-sections.docx` is independently generated with
`python-docx`. Its two differently sized sheets each have 12 pt and
19.5 pt runs on the same baseline. The renderer tests check both sheets'
SVG transforms and compare their bytes between native Rust and Wasm.

`physical-renderer-table-layers.docx` independently combines a fixed-grid
table with a PNG on one sheet. The doubly merged row has two empty
continuations and no extra height; its restart row already reserves enough
for both cells. The tests also verify that image ink follows the table layer.

The [cross-target consumer check](../../docs/RENDERER-LAYERS.md#cross-target-consumer-check-67)
also compares physical geometry and typed diagnostics in Firefox and verifies
decoded pixels independently of SVG byte equality.
