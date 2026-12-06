# All-features visual inspection catalog

The optional `--guarded-bold INPUT.docx OUTPUT.docx` companion demonstrates
the preserving Bold edit on `guarded-format-source.docx` from the installed
editor parity fixtures. It selects scalar offsets 1–5 across two original
runs; the neighboring runs, header, named styles and underlining stay
in the original package. Inspection checks raw shape before reporting
effective Bold/Italic; the fixture does not qualify general styled content.

| Guarded action | Rust | Python | JavaScript |
| --- | --- | --- | --- |
| Inspect | `doc.guarded_formatting()?.paragraph(&anchor)?` | `doc.guarded_formatting(anchor)` | `doc.guardedFormatting(anchor)` |
| Stage | `guard.preview(&anchor, 1, 5, GuardedFormatEdit::Bold(true))` | `doc.preview_guarded_formatting(anchor, 1, 5, "bold", True)` | `doc.previewGuardedFormatting({ target: anchor, start: 1, end: 5, kind: "bold", value: true })` |

The optional `--text-copy INPUT.docx OUTPUT.docx` companion of the Rust,
Python and Node catalogs demonstrates a **new, intentionally lossy text
copy**, not an edit to the source. Body and nested table paragraphs are
flattened in XML order. The first explicitly styled Title moves to a
separate field. The copy keeps tabs, line breaks and empty paragraphs, not
tables, other stories, source styles or edit anchors. The installed DOCX
editor parity check compares full archive bytes across the bindings and
uses python-docx for independent readback.

| Operation | Rust (`rocx::editor_demo`) | Python (`rocx.editor_demo`) | JavaScript (`editorDemo` from `rocx-docx`) |
| --- | --- | --- | --- |
| Built-in proposal | `sample()` | `sample()` | `await editorDemo.sample()` |
| Read a text copy | `open_docx(bytes)` | `open_docx(bytes)` | `await editorDemo.openDocx(bytes)` |
| Export a fresh file | `export_docx(&model)` | `export_docx(model)` | `await editorDemo.exportDocx(model)` |
| Check preserving upload and Title metadata | `preserving_leading_title(bytes)` | `preserving_leading_title(bytes)` | `await editorDemo.preservingLeadingTitle(bytes)` |
| Compare member payloads | `same_package_payloads(left, right)` | `same_package_payloads(left, right)` | `await editorDemo.samePackagePayloads(left, right)` |

The experimental [layout consumer samples](../crates/rocx-layout/README.md)
use the standalone, unpublished layout crate. Their output is page geometry;
the bound editing samples also compare inserted, replaced or deleted text
and package bytes. The unpublished [renderer example](../crates/rocx-render/README.md)
draws a physical page from glyph outlines and supported paint layers. The checkout-only
Wasm adapter exposes the same SVG painter; it is not a packaged editor
feature or part of the installed Python API. The layout consumers still share
physical rows, scalar hits, wrap affinities and selection rectangles.
The working-text fixture covers an eligible paragraph edited in memory across
several revisions, then exported from the original source. This sample does
not claim working-draft support for every catalog feature. The parity trace
disables the paragraph cache and checks that `apply` and `cancel` still
reuse unchanged wraps from the live draft in Rust, installed Python and Wasm.
The same fixture checks `source_paragraphs(geometry)` in Rust and Python
and `sourceParagraphs(geometry)` in Wasm: the current source-order body,
including empty paragraphs and authored line breaks, with stale and foreign
geometry rejected. The browser demo uses this projection for its read-only
source view and plain-text copy, not for reconstructing rich DOCX content.
The separate size-aware layout fixture covers inherited and direct Latin
sizes and preserves the existing paragraph style when exporting a draft.
The [direct justification fixture pair](../crates/rocx-layout/tests/fixtures/justification.md)
compares natural and justified soft wraps, scalar geometry, and exact
neighbor-edit preview bytes. It uses `open_sized_section_pages` in Rust and
installed Python and `openSizedSectionPages` in Wasm.
The trailing page-break fixture also has an explicitly left-to-right `start`
alignment variant. It uses the same sectioned openers and checks equivalent
geometry, read-only break text, and exact preview bytes.
The paragraph-break fixture verifies direct `pageBreakBefore` against
physical geometry and preserves it when exporting a text edit.
The equal-column fixtures verify source-order rollover, gutter hits, and
the optional generated separator in the guarded `NextPage` profile. Read the
rule with `page_column_separator` (Rust), `page_column_separator_json`
(Python), or `pageColumnSeparator` (Wasm). The full catalog still needs
grid and same-sheet section interactions.
The logical page-number fixtures qualify decimal and lower-Roman
labels and positive restarts at ordinary `NextPage` boundaries.
`page_number_label` (Rust), `page_number_label_json` (Python), and
`pageNumberLabel` (Wasm) return metadata; they do not evaluate fields.
The separate experimental [line-numbering fixtures](../crates/rocx-layout/tests/fixtures/line-numbering.md)
cover the three restart policies, direct suppression, and right-aligned
gutter ink without changing body hits. Read the paint with `page_line_numbers`
(Rust), `page_line_numbers_json` (Python), or `pageLineNumbers` (Wasm).
The independent samples are not a claim that the mixed sections catalog opens.
The NextPage fixture renders two differently sized sheets, keeps global
body paragraph coordinates, and previews an edit in the later section.
The separate sectioned face fixture uses the pinned DejaVu/Noto catalog
across two section sizes, exercising inherited faces, an empty row, and
an edit in the later section. Open it with `open_direct_font_section_pages`
(Rust and Python) or `openDirectFontSectionPages` (JavaScript); this
experimental profile is for ordinary body paragraphs only.
The same opening has a separate Writer-derived probe for literal inherited
East Asian and complex-script font names that are unused by printable
ASCII body text. It compares geometry and preview bytes without qualifying
the untouched Writer export, non-ASCII routing, or fallback.
The default-story fixture repeats shared header and footer text across
sheets, wrapping the inherited header at each section's width. These
margin layers are read-only and separate from body editing.
The aligned-story fixture centers the same shared header and right-aligns
the same shared footer at each section's width. Rust `page_story`, Python
`page_story_json`, and JavaScript `pageStory` report the adjusted row origins.
The first/even story fixture exercises title-page precedence and leaves
missing inherited variants blank instead of falling back to defaults.
The colored-story fixture adds direct RGB to the same first/even/default
slots and inherited parts. Inspect story-local `glyph_colors` in Rust's
`page_story` or Python's `page_story_json`, and `glyphColors` in JavaScript's
`pageStory`. The checkout-only consumers compare story geometry and exact
body preview bytes; native and Wasm also compare the painted SVG.
The odd-section fixture adds a physical blank page without edit positions
and keeps the later section's source coordinates unchanged.
The decimal-list fixture paints independent counters for two interleaved
instances without adding label text to the editable paragraph.
The keep-with-next fixture moves a fitting paragraph pair to the next
sheet and tests reflow when the trailing paragraph changes length.
The widow-control fixture balances four wrapped rows across two sheets
without changing line wraps or editable offsets.
The fixed-grid table fixture moves a whole row onto a sheet with no
editable body text and preserves the table when editing a later paragraph.
The horizontal-span fixture wraps one physical cell at the combined width
of two grid columns, without adding body text stops.
The repeated-header fixture paints the leading row on a continuation
sheet while retaining the original source row identity.
The vertical-merge fixture keeps connected table rows on one sheet and
paints only the restart cell's text.
The minimum-row-height fixture moves a later paragraph without changing
the table's cell wrapping.
The direct-RGB fixtures change body ink colors without changing cached
shaping, pagination, or scalar hits.
Changing only a hyperlink target preserves body scalar regions and cached
placement. The demo does not follow it. Rust `page_links()`, Python
`page_links_json()`, and JavaScript `pageLinks()` expose link regions. The
[hard-break controls](../crates/rocx-layout/tests/fixtures/hyperlink-breaks.md)
separately qualify one standalone ordinary break in a direct external link.
The [linked-tab controls](../crates/rocx-layout/tests/fixtures/hyperlink-tabs.md)
isolate a standalone tab and explicit left stop through the same APIs.
The [linked-picture controls](../crates/rocx-layout/tests/fixtures/hyperlink-pictures.md)
use Rust `page_images()`, Python `page_images_json()`, and JavaScript
`pageImages()` for separate drawing target metadata rather than a text range.
The [locked REF controls](../crates/rocx-layout/tests/fixtures/locked-ref.md)
use the sectioned layout opener in all three languages. They exercise
a saved result without resolving the target or qualifying the catalog's
switched, nested, and rich-field combinations.
The [nested field controls](../crates/rocx-layout/tests/fixtures/nested-cache.md)
exercise locked same-encoding children and direct RGB saved results through
`open_sized_section_pages` (Rust and Python) and
`openSizedSectionPages` (JavaScript).
The [default and variant header/footer link controls](../crates/rocx-layout/tests/fixtures/header-links.md)
expose `links` in Rust `page_story()`, Python `page_story_json()`, and
JavaScript `pageStory()`, independent of body link regions.
The direct bookmark fixture exposes a Unicode-scalar range spanning sheets
with no change to glyphs or caret hits. Rust, Python, and JavaScript check a
read-only bookmark paragraph and preserve its markers when exporting an edit
in a different paragraph.
The [direct bookmark-link fixtures](../crates/rocx-layout/tests/fixtures/bookmark-links.md)
check that `bookmark_links()` (Rust), `bookmark_links_json()` (Python), and
`bookmarkLinks()` (JavaScript) expose source and destination ranges or a
collapsed destination point without
altering hits, paint or placement. An unrelated preview preserves the links
and the destination markers.
The [overlap and nesting controls](../crates/rocx-layout/tests/fixtures/overlapping-bookmarks.md)
exercise same-paragraph bookmark ordering through those same APIs.
The [cross-paragraph controls](../crates/rocx-layout/tests/fixtures/cross-bookmarks.md)
add an explicit `end_paragraph` for a different endpoint paragraph.
The [comment controls](../crates/rocx-layout/tests/fixtures/comment-ranges.md)
exercise guarded paragraph-local ranges and separate rich story metadata
via Rust `comment_ranges()`, Python `comment_ranges_json()`, and JavaScript
`commentRanges()`. Cross-paragraph ranges also report `end_paragraph`.
These controls do not qualify the catalog's combined cross-story
comment and rich-link interactions.
The inline PNG fixtures paint an image-only sheet and reuse its position
when only the package pixels change. The guarded
[inline JPEG](../crates/rocx-layout/tests/fixtures/inline-jpeg.md) and
[inline BMP](../crates/rocx-layout/tests/fixtures/inline-bmp.md) fixtures
use the same placement and original-byte paint layer. See the [layout API
spellings](../crates/rocx-layout/README.md) for Rust, Python and JavaScript.
The [inline TIFF controls](../crates/rocx-layout/tests/fixtures/inline-tiff.md)
preserve the original media under `image_bytes` (Rust/Python) and
`imageBytes` (JavaScript), while `image_paint` (Rust/Python) and
`imagePaint` (JavaScript) provide the browser-compatible payload.
The [inline crop controls](../crates/rocx-layout/tests/fixtures/inline-crop.md)
show the selected source quadrant without changing the drawing extent.
Crop metadata is exposed by `page_images` (Rust), `page_images_json`
(Python), and `pageImages` (JavaScript).
The same methods report explicit flip switches in the
[axis-only controls](../crates/rocx-layout/tests/fixtures/inline-flip.md).
The [square rotation controls](../crates/rocx-layout/tests/fixtures/inline-rotation.md)
report `rotation_degrees` through the same methods. The catalog's combined
crop, arbitrary rotation, and flip remains outside the layout profile.
The [standalone inline ellipse](../crates/rocx-layout/tests/fixtures/inline-ellipse.md)
exposes bounds and fill through `page_ellipses` (Rust), `page_ellipses_json`
(Python), and `pageEllipses` (JavaScript). The outlined catalog shapes
remain outside this profile.
The separate [Office Math controls](../crates/rocx-layout/tests/fixtures/math-fraction.md)
qualify one standalone stacked numeric fraction. Read the atomic
paint box via `page_fractions` (Rust), `page_fractions_json` (Python),
or `pageFractions` (JavaScript). The catalog's mixed inline math is
not covered by this standalone profile.
The [standalone column chart controls](../crates/rocx-layout/tests/fixtures/column-chart.md)
exercise an atomic literal series, signed values and label paint through
`page_charts` (Rust), `page_charts_json` (Python), and `pageCharts`
(JavaScript). These fixtures qualify the chart in isolation, not layout
of the complete catalog.
The [labeled rectangle and ellipse controls](../crates/rocx-layout/tests/fixtures/labeled-shapes.md)
exercise `page_labeled_shapes` (Rust), `page_labeled_shapes_json` (Python),
and `pageLabeledShapes` (JavaScript), separately from the catalog's text
boxes and broader shape formatting.
The same controls exercise a guarded, multiline inline DrawingML box
with separately sized and colored lines via `page_text_boxes` (Rust),
`page_text_boxes_json` (Python), and `pageTextBoxes` (JavaScript).
A separate fixture exercises one foreground page-relative `wrapNone`
box through the same APIs. Neither profile establishes WPS or
wrapped floating text box layout.

The [nine-level numbering alias controls](../crates/rocx-layout/tests/fixtures/numbering-alias.md)
exercise one reciprocal decimal numbering alias via `page_list_labels`
(Rust), `page_list_labels_json` (Python), and `pageListLabels`
(JavaScript). The catalog's mixed-format linked levels are not covered
by this isolated layout profile.
The same APIs report the [concrete level replacement controls](../crates/rocx-layout/tests/fixtures/numbering-replacement.md),
which change one unlinked single-level instance from decimal to Roman
labels without changing the other instance or reserving extra body space.
The [mixed legal-numbering controls](../crates/rocx-layout/tests/fixtures/mixed-list-labels.md)
exercise guarded Roman/decimal templates with fixed hanging and tab
geometry, not the catalog's broader heading and label combinations.
The [explicit restart controls](../crates/rocx-layout/tests/fixtures/numbering-restart.md)
verify that a nested level can keep its own counter across branches
without keeping skipped ancestors active.
The [catalog-derived numbering projections](../crates/rocx-layout/tests/fixtures/catalog-numbering.md)
exercise its bullet owner, shared instance and alias at two default
tab intervals, and the style-owned Roman replacement. The numbering
XML is preserved. These projections do not establish layout of the
full catalog.
The [multilevel override controls](../crates/rocx-layout/tests/fixtures/multilevel-overrides.md)
exercise independent concrete slots and a zero-start decimal level.
The [physical alignment controls](../crates/rocx-layout/tests/fixtures/numbering-alignment.md)
keep the body tab fixed while generated label alignment changes.
The wider-margin catalog projection preserves the original nine-level
numbering part. Use Rust `LayoutSession::with_numbering_oblique`, Python
`LayoutSession.with_numbering_oblique`, or JavaScript
`ExperimentalLayoutSession.withNumberingOblique` with the pinned
Book/Oblique pair, then open sized section pages. Only the effective
italic label uses the oblique face; the body remains regular.
Independent [numbered table cells](../crates/rocx-layout/tests/fixtures/numbered-table-cells.md)
keep generated numbers out of body hits. Inspect cell labels with Rust
`page_table_rows`, Python `page_table_rows_json`, or JavaScript `pageTableRows`.
The [numbered margin-story controls](../crates/rocx-layout/tests/fixtures/numbered-margin-story.md)
expose their separate label layer with Rust `page_story`, Python
`page_story_json`, or JavaScript `pageStory`.
The [direct bold format-revision controls](../crates/rocx-layout/tests/fixtures/format-revision.md)
exercise one selectable, read-only revision in final view through
`open_weight_pair_format_revision_pages` (Rust and Python) and
`openWeightPairFormatRevisionPages` (JavaScript).
The [margin field controls](../crates/rocx-layout/tests/fixtures/margin-fields.md)
compare saved metadata results via `open_sized_section_pages` (Rust and
Python) and `openSizedSectionPages` (JavaScript) without evaluating them.
The same story layer displays locked simple `PAGE` and `NUMPAGES` caches
without updating them as the sheet number or count changes.
The [default-tab controls](../crates/rocx-layout/tests/fixtures/default-tabs.md)
use an explicit settings pitch and no paragraph stop list through the same
Rust, Python, and JavaScript openers.
The minimum-line-spacing fixture reserves more physical row space
without changing glyph wraps or caret bounds.
The [direct automatic line-spacing fixtures](../crates/rocx-layout/tests/fixtures/auto-line-spacing.md)
isolate the multiplier used by the catalog's `Multiple` and legacy
`line_spacing` examples. Rust and Python `open_sized_pages` and JavaScript
`openSizedPages` compare wrapping, pagination, caret hits, and preview bytes
at 1× and 1.25×. This does not admit the full headings or defaults catalog.
The direct single-underline fixtures compare paint-only revisions with
the same wraps, pagination, and body scalar geometry.
The explicit left-tab fixtures compare selectable, glyphless advances
and shape reuse after moving one declared stop.
The simple-field fixtures render stored text without evaluating the
instruction and keep the field paragraph read-only.
The [complex-field fixtures](../crates/rocx-layout/tests/fixtures/stored-complex-fields.md)
exercise the same stored-text rule in Rust and Python
`open_sized_section_pages` and JavaScript `openSizedSectionPages`.
They reject a dirty cache and compare neighbor-edit bytes across hosts.
The [complex metadata field fixtures](../crates/rocx-layout/tests/fixtures/stored-metadata-fields.md)
also exercise clean bare `AUTHOR` and `TITLE` caches in these openers
(`SUBJECT` is covered by the native guard tests).
The authoring catalogs include clean locked simple and complex `TITLE` examples,
using `FieldInstruction::raw` (Rust), `FieldInstruction.raw` (Python), and
`{ kind: "raw", text: " TITLE " }` (JavaScript).
They also include labeled, clean locked complex `PAGE` and `NUMPAGES`
caches using `FieldInstruction::Page` / `FieldInstruction::NumPages` (Rust),
`FieldInstruction.page()` / `FieldInstruction.num_pages()` (Python), and
`{ kind: "page" }` / `{ kind: "numPages" }` (JavaScript). The sized sectioned
opener displays these placeholders without recalculating them; an unlocked
page field is still rejected.
The [simple-field controls](../crates/rocx-layout/tests/fixtures/stored-simple-fields.md)
exercise that same lock requirement through Rust/Python
`open_sized_section_pages` and JavaScript `openSizedSectionPages`. They use
deliberately nonnumeric saved text to distinguish display from evaluation.
The tracked-text fixtures display inserted but not deleted text,
without accepting or rejecting the package revisions.
The inline control fixtures render the same stored text when only the
control tag changes, reusing layout and preserving the wrapper.
The separate [pinned locked-control fixtures](../crates/rocx-layout/tests/fixtures/locked-weight-controls.md)
show a real regular-to-bold stored-run switch, not a new authoring operation.
Rust/Python `with_weight_pair` then `open_weight_pair_section_pages`, and
JavaScript `withWeightPair` then `openWeightPairSectionPages`, keep the
control paragraph read-only and replay the same neighboring preview bytes.
The pinned final-text pair also compares direct insertion/deletion paint
and read-only source hits in a separate paragraph alongside that cache.
The published `.template.docx` and its theme font remain outside this profile.
The [pinned weighted-cell controls](../crates/rocx-layout/tests/fixtures/weight-pair-cells.md)
qualify direct regular and bold in a read-only table using
`open_weight_pair_table_pages` (Rust/Python) or `openWeightPairTablePages`
(JavaScript). The controls also check read-only Book-face margin stories in
this profile, including inherited spacing in ordinary top-anchored
headers, without admitting either unchanged header catalog. The full
catalog audit still uses the sized sectioned opener.
The direct footnote fixtures compare a one-row and two-row note band.
An independent hard-break variant keeps both note rows in one paragraph
without adding a body text stop. The catalogs author the same break type
using `Break::new(BreakType::Line)` (Rust), `Break()` (Python), and
`declarative.Break({ breakType: "line" })` (JavaScript).
The reference moves when the larger note no longer fits on its old sheet.
The multiple-footnote fixtures stack two note bands, reuse placement on a
same-height text change, and move the second note with its reference on spill.
The authored footnote numbering fixtures start at 7 and compare decimal,
lower-Roman, and upper-Roman labels. Only note settings change; the wider
Roman prefix can move its reference and band to another sheet.
Roman numbering fixtures preserve body positions when only label case changes.
The two-level decimal fixtures show independent parent and child counters,
default child restarts, and page reuse after a numbering-only edit.
The [direct nine-level decimal controls](../crates/rocx-layout/tests/fixtures/deep-decimal-lists.md)
exercise the same cumulative template policy in Rust/Python
`open_sized_section_pages` and JavaScript `openSizedSectionPages`.
They do not qualify the catalog's style-linked and mixed-format lists.
The [literal bullet fixture](../crates/rocx-layout/tests/fixtures/bullet-lists.md)
reuses body placement and scalar offsets when a direct decimal level changes
to the catalogs' `•`. The guarded layout fixture is separate from the
catalog's style-linked bullet instances and overrides on non-decimal or
multilevel lists. The [decimal start override fixture](../crates/rocx-layout/tests/fixtures/decimal-lists.md)
shows the guarded single-level layout use of the existing concrete
`start_overrides` (Rust and Python) / `startOverrides` (JavaScript)
authoring capability.
The direct-font fixtures change one paragraph's face without changing its
text. The Rust, installed Python, and Wasm checks compare face slots,
positioned geometry, and exact source-bound preview bytes.
The inherited-font fixtures change only a base paragraph style's face.
They cover direct precedence, alternate face metrics for empty paragraphs,
and preview edits that preserve the style part.
The trailing inline page-break fixtures move the successor without
changing text offsets, preserve the original break during edits to the
successor, and compare cached layout with a fresh opening.
The split-row fixtures preserve the original table row identity on
two sheets while exposing only the cell lines painted in each fragment.

The catalog's block control is also inspected in all three languages: Rust
`BodyBlock::ContentControl`, Python `BodyContentControl`, and JavaScript
`kind: "contentControl"` report the source tag, alias, and lock. Its contents
remain opaque in the block view. The separate `ImportedDocument::controls()`
(Rust), `ImportedDocument.controls` (Python), and `ImportedDocument.controls()`
(JavaScript) inspection returns physical controls with a context, source ID,
and snapshot anchor. The run-text catalog output also patches the caption alias
using `ControlEdit` with `preview_with_controls`, `preview(..., controls=...)`,
and `preview({controls: ...})`, respectively.

The `.controls.docx` sample selects **Pending** in Review status, wraps the
editor-label paragraph, then replaces that wrapper with the plain-text control
**Imported plain-text sample**. Each catalog also previews unwrapping it.
Rust uses `control_sites`, `preview_wrap_control`, `preview_replace_control`,
`preview_control_choice` and `preview_unwrap_control`; Python uses the same
spellings (`control_sites` is a property); JavaScript uses `controlSites`,
`previewWrapControl`, `previewReplaceControl`, `previewControlChoice` and
`previewUnwrapControl`. [Target, choice and lock rules](../docs/EDITOR-PARITY.md).

Imported style metadata is available as `ImportedDocument::styles()` in Rust,
`ImportedDocument.styles` in Python, and `ImportedDocument.styles()` in
JavaScript. The optional result identifies the source part and lists direct
style IDs, kinds, names, base/next/linked references and property-group XML.
Missing kinds and unknown kind values are distinct. An in-memory sample clears
a first-row bold toggle, patches just the `lang.eastAsia` attribute in the
same region, replaces last-row formatting and adds a numbering style
for the existing list 60. These use Rust `StyleEdit::{Field,Region,Add}`,
Python `StyleEdit.field/region/add`, and JavaScript `field`/`region`/`add`
style edits. Inspection reports direct stored markup, not inherited formatting.
The [editor oracle](javascript_editor_oracle.rs) and installed Python/JS parity
samples additionally create a missing catalog and migrate a header, body, and
derived style using `StyleEdit::Retarget` / `StyleEdit.retarget` / `op: "retarget"`.
The mixed run-text output creates numbering style `Reviewed List`,
its instance 9049, abstract 9048, concrete start and replacement level in one
preview. Readback checks the style binding and the reciprocal `styleLink`.

These are independent authoring programs using the public APIs, not wrappers
around a shared prebuilt document or XML fixture:

- [Rust entrypoint](all_features.rs), with [support modules](showcase/).
- [Python program](all_features.py).
- [JavaScript program](javascript/catalog.mjs) using named `declarative` factories,
  with a [Node CLI](javascript/catalog-node.mjs).

Each catalog inspects authored insertion and deletion wrappers through Rust
`ImportedInlineNode::Revision`, Python `ImportedRevision`, and JavaScript
`kind: "revision"`. Using the header-source document, each catalog also stages
a tracked replacement, then independently moves the labeled paragraph's run
and rejects that move by its two wrapper anchors. These in-memory samples use
Rust/Python `preview_tracked_text`, `preview_tracked_move`, `preview_revision`;
JavaScript `previewTrackedText`, `previewTrackedMove`, `previewRevision`.
The same sample independently proposes bold on a plain body run with
Rust/Python `preview_tracked_bold` or JavaScript `previewTrackedBold` and
inspects the reviewer's name on the reopened run.
Each catalog also proposes a plain paragraph before a labeled paragraph,
reads the mark and rejects the whole insertion using the paragraph anchor
(`preview_tracked_paragraph` / `preview_paragraph_revision`, JavaScript
`previewTrackedParagraph` / `previewParagraphRevision`).

## Generate and verify

The three catalogs reopen the labeled bookmark range and check that its text
is not offered for control wrapping or tracked bold. The installed-editor
oracle also removes a range, proposes bold, refuses a colliding bookmark, then
accepts the proposal and wraps the reviewed paragraph.

From the repository root, using the provisioned development environment:

```sh
UV_PROJECT_ENVIRONMENT=.venv-opencode TMPDIR=/tmp/opencode uv run --no-sync python tools/check_examples.py
```

This builds/runs the Rust and Python examples, compares complete DOCX ZIP bytes for the final,
template, batch-edited, controls and run-text catalogs and the seven story artifacts, verifies
content and prints SHA-256 hashes for the main catalogs and header-scope artifacts.
Output:

- `examples/all_features-rust.docx`
- `examples/all_features-python.docx`
- `examples/all_features-rust.template.docx` and
  `examples/all_features-python.template.docx` (small intermediate templates).
- `examples/all_features-rust.edited.docx` and
  `examples/all_features-python.edited.docx` (separate imported edits).
- Paired `.header-source.docx`, `.header-shared.docx`, and `.header-local.docx`
  artifacts: a two-section source with six inherited header/footer slots and two
  independent transactions, each combining an alignment patch, a table insertion,
  and a default-header image. The `.header-first-shared.docx` and
  `.header-first-local.docx` artifacts separately preview first-page images.
- `.footer-even.docx` edits text in the shared footer and forks an image into
  only the second section's even footer. `.entry-text.docx` inserts a labeled
  external hyperlink into a footnote, an endnote with the same ID in another
  part, and a comment. Each relationship belongs to its respective entry part.
- `.entry-edits.docx` inserts a reference after “Footnote reference”, creates
  footnote 47 (“Lifecycle note”), appends “Second note paragraph” and updates
  the structured reviewer's initials to “ED”. The rest of the package is checked
  against the original payloads.
- `.story-blocks.docx` creates, unlinks, and relinks a first-page footer, then
  adds a fixed-width table and a paragraph with a labeled hyperlink to a
  section-local header. The second section keeps the original header.
- `.run-text.docx` combines scalar-range edits, point insertion and run text edits, a resolved paragraph
  insertion, a caption control alias patch, and three resource edits: core title
  “Edited resource sample”, centered paragraph-default alignment and shared
  abstract numbering level (100, 0) start 7.
- `.objects.docx` edits a picture description, redirects another picture's
  asset, resizes a text box, removes an ellipse, replaces a shape/chart and
  fraction, patches rectangle geometry, grows a forked literal chart series,
  wraps a sibling paragraph, and inserts a shared picture in a footnote. See the
  [Rust, Python and JavaScript operation spellings](../docs/EDITOR-PARITY.md#drawing-and-fraction-occurrences).
- `.controls.docx` demonstrates selection, wrapper insertion and complete
  replacement with a plain-text definition.

Generated documents are ignored by Git. Copy them elsewhere to retain a visual
baseline before regenerating. Append `--output-dir /path/to/directory` to choose
another directory. Run either authoring program alone:

```sh
cargo run --locked --example all_features -- examples/all_features-rust.docx
UV_PROJECT_ENVIRONMENT=.venv-opencode uv run --no-sync python examples/all_features.py examples/all_features-python.docx
```

For JavaScript, install the `rocx-docx` tarball where the example can resolve it,
or copy `author.mjs`, `catalog-node.mjs`, `catalog.mjs`, and the `catalog/` directory into an
installed Node consumer. From the repository root with the package installed:

```sh
node examples/javascript/catalog-node.mjs crates/rocx-core/tests/fixtures/images /path/to/js-output
UV_PROJECT_ENVIRONMENT=.venv-opencode uv run --no-sync python tools/check_examples.py --javascript-dir /path/to/js-output
```

The CLI writes `all_features-javascript.docx`,
`all_features-javascript.template.docx`, `all_features-javascript.edited.docx`,
`all_features-javascript.header-source.docx`, `all_features-javascript.header-shared.docx`,
`all_features-javascript.header-local.docx`, `all_features-javascript.header-first-shared.docx`,
`all_features-javascript.header-first-local.docx`, `all_features-javascript.run-text.docx`,
`all_features-javascript.footer-even.docx`, `all_features-javascript.entry-text.docx`,
`all_features-javascript.entry-edits.docx`, `all_features-javascript.story-blocks.docx`,
`all_features-javascript.controls.docx` and `all_features-javascript.objects.docx`. Repeat
`--javascript-dir` to check multiple runtime outputs. The checker requires fifteen exact byte matches and
separately checks authored content, edit placement and untouched ZIP payloads.

In Chromium, import `generateCatalog` from `catalog.mjs` with the installed
package resolved by a bundler or import map. Pass a filename-to-`Uint8Array`
map of the six image fixtures, or an async function that reads a fixture by
basename. The function returns `final`, `template`, `edited`, `headerSource`,
`headerShared`, `headerLocal`, `headerFirstShared`, `headerFirstLocal`, `footerEven`, `entryText`, `entryEdits`, `storyBlocks` and `runText` byte arrays; use the exported `catalogNames`
to name output files. The common module never reads DOCX fixtures or performs I/O
except through the caller's image loader. Node uses `imageFile()` for the
named-image sample; the browser supplies named bytes.

After native changes, rebuild the editable Python extension first using the
repository's locked native rebuild command. A stale native extension can cause
an actual parity failure.

The final catalog has 20 schema-covered parts plus OPC relationships checked by
the schema validator.
Future intentional feature additions will change this baseline; equality is
checked against the other implementation, not against a permanently fixed hash.

## Inspection guide and coverage inventory

The editor acceptance tests reopen each generated catalog through its own
public imported-document binding. They check typed values and story/anchor
behavior separately from exact byte comparisons, ZIP/relationship checks and
viewer inspection. See the [editor acceptance map](../docs/EDITOR-ACCEPTANCE.md)
for the distinction between typed, opaque and untested operation scopes.

The editor reads the labeled footnote, endnote and structured comment back as
separate entries. The two ordinary notes both use ID `0` in different parts.

The Rust, Python and JavaScript `.run-text.docx` examples replace the labeled direct run before
the bookmark hyperlink and replace `[0, 8)` of the separate alignment label
with `Ranged 📝`, then insert ` + point` at original position 8. The checker compares exact bytes, reopens the paragraph
and verifies every untouched package payload against the source catalog.

Each sample names its requested feature in ordinary text before/within it.
Heading samples say **“This is a Heading 1”** through **“This is a Heading 9”**;
numbered topic headings are separate navigation aids. The machine-readable
[declaration/field inventory](showcase/coverage.json) guards API drift. It lists
supported fields, not every Cartesian combination in every story/input form.

| Location | Functionality exercised |
| --- | --- |
| Start and retained template paragraph | Two-stage template creation, insertion at paragraph index 1, cross-run replacement `{{replace}} → REPLACED`, supported-story edit scope and retained template content. |
| Template safety | The catalog edits an unsigned template. The engine rejects templates declaring an OPC signature origin; rejection is tested separately because it does not produce a document. The template stage also accepts imported text changes and a paired move before adding new revisions. |
| Custom document properties | `Project` is retained as `Atlas`; `Review status` changes from `Pending` to `Draft & review`; the boolean `Review complete` changes from false to true, and `Published` is added as an explicit false. |
| Template compatibility | The catalog labels rejection of unsupported mandatory namespaces on edited part roots and ordinary WordprocessingML descendants. Rejection is tested separately because it produces no document. |
| Extended document properties | Inspect the document's metadata: Company is `Atlas & Co.` and Manager is `Taylor`. |
| Defaults and Properties dialog | Run defaults (Calibri 11 pt), paragraph defaults (4 pt after, 1.1 lines); creator/title/subject/description/keywords/category/comments/version; fixed snapshot/render timestamps. Defaults remain separate from direct content properties. |
| 01 Paragraphs/headings | Heading 0/no heading through 9; all nine alignments; multiplier/exact/minimum line heights and legacy line spacing; before/after spacing; left/right/first-line/hanging point indents; keep-lines/next, widow control, page-break-before and explicit false values. |
| 01 Imported editor | All three APIs inspect the generated body and preview an anchored center-alignment patch followed by a declarative two-column fixed-width table. Each reopens the edited package, inspects the physical cells, and resolves a read-only run anchor in the second cell. The first cell has a bold label; the second has two distinct runs that read “Fixed-width second column.” Coverage rejects merging those runs even when their visible text is unchanged. The table appears only in the edited catalog; other package parts retain their exact payload bytes. |
| Combined body and default-header transaction | One default header is shared by two sections. The APIs resolve the labeled header run and hyperlink's snapshot-scoped anchors with `inline_at` or `inlineAt`. Inherited aliases of the same physical part yield equal inline anchors; the image edit target is still section-scoped. Both previews center the labeled body paragraph and insert a table immediately after it, in the same transaction as the header edit targeting the second section. Shared mode changes the header used by both; section-local copies it and changes only the second section. Exact byte parity and package checks cover all three artifacts, including body changes, part-local relationships, image counts, and untouched payloads. |
| Inherited header/footer inspection | The same source labels five additional slots: first/even headers and default/first/even footers. The first section defines each; the second inherits each. All three APIs inspect all six slots in order and resolve their physical inline anchors. Package and python-docx checks verify that editing the default header leaves the other slots inherited with unchanged content. |
| 01 Tabs | All eight authored alignments including start/end/bar/clear; all six leaders; signed positions and explicit clear at −12 pt. The gallery is not a layout input. The separate [experimental tab fixtures](../crates/rocx-layout/tests/fixtures/aligned-tabs.md) demonstrate guarded center/right geometry via `open_sized_section_pages` (Rust and Python) and `openSizedSectionPages` (JavaScript). |
| 02 Runs | Bold/italic/strike/caps/small-caps/super/subscript; false overrides; literal fonts and point sizes; RGB/automatic color; all 16 theme slots with tint/shade; all seven underline styles; Unicode, preserved spaces, empty runs, literal tabs/newlines. A labeled chainable-setter sample shows omitted, enabled and explicitly disabled bold (with italic enabled); builders alter Rust authoring syntax only, not OOXML features. See [the builder contract](../docs/FORMATTING.md#rust-chainable-authoring-setters). |
| 02 Script requests | Independent paragraph bidi, run RTL/complex-script flags, complex-script bold/italic/size, three language slots and literal East Asian/complex-script fonts; true/false cases. |
| 03 Styles | Forward paragraph/character bases, next style and reciprocal opposite-kind links; direct character reference/override; legacy paragraph-style inch indents; update existing template paragraph/character styles while retaining unspecified bold. No computed effective formatting. |
| 04 Tables | Fixed widths, explicit autofit and default allocated grid; all six table-border sides, all four cell-border sides, both line kinds; shading; top/center/bottom cell alignment; all margin sides including zero; horizontal spans and vertical restart/continue; short-row padding; nested tables with trailing paragraphs; all-disabled TableLook (mask 0600). Narrow 2160-twip tables label all five inline-table alignment tokens; existing tables retain omitted alignment, and paragraph alignment is separate. |
| 04 Rows/text flow | Exact/minimum heights, repeat-header/cannot-split true/false; 36-row pagination sample; all six cell text directions. |
| 05 Conditional styles | Separate labeled tables for all 13 region inputs, including base whole-table; all six TableLook activation flags explicitly enabled (mask 01E0); run/font/color/script/language requests, paragraph alignment/spacing/line-height/tabs/bidi and cell shading. Properties stay in style definitions, not direct cells. |
| 06 Lists | Nine levels/references, decimal/lowerRoman/bullet formats, abstract starts and literal text, concrete level-0 restart at 7 and level-8 override at zero; concrete level-0 lowerLetter replacement combined with restart, and level-1 upperRoman replacement-only. Abstracts remain unchanged. Format/text are open strings, not finite enum galleries. Legal-numbering requests (including false), suffix choices, level restarts (zero never restarts; trigger 1 is one-based), start overrides, label alignment, bold/italic, point indents and registered heading styles are labeled on abstract/replacement levels; omitted levels retain consumer defaults. Concrete instances 61/62 share abstract bullet definition 100, with a start override on 62; Catalog Bullets links instance 61 reciprocally to abstract 100, and instance 63 inherits through a level-free abstract definition. Separators and label positioning are consumer-generated; the viewer computes labels, while checks inspect `numFmt` and `isLgl`. |
| 06 Links/ranges | External URL with tooltip/history and explicit display formatting; internal bookmark link; overlapping/cross-paragraph bookmarks and comment range; history=false; text/image/tab/break hyperlink children. Header/comment/note links use owner-local relationships. |
| 06 Imported editor inline structure | The labeled paragraph has one direct run followed by a bookmark hyperlink containing two separate runs. Each editor inspects the boundaries and reads nodes back by their snapshot-scoped anchors. Coverage checks the original and batch-edited packages and rejects merged runs even when the visible text is unchanged. The hyperlink can be a whole-inline target; its child runs are inspection-only. |
| 06 Comments | Plain cross-paragraph range; structured paragraph/table/image/link story with author/date/initials; paragraph/run convenience comments with author overrides. Inspect the comments pane. |
| 06 Notes | Footnote/endnote references and distinct kind/id=0 definitions; rich footnote paragraph/table/image/link story and endnote body. Document-wide placement, formats, starts and restart modes are labeled separately. Automatic special note entries are infrastructure, not ordinary visible notes. |
| 06 Fields | PAGE/NUMPAGES/REF/TOC/raw DATE in simple and complex forms; nested cache, dirty/locked true/false. Caches are labeled placeholders, not evaluated values. |
| 06 Revisions and controls | Tracked insertions/deletions with review metadata and future-edit tracking explicitly disabled; authored move with common source/destination name. Labeled inline rich-text control (alias, tag, lock, formatted content), block control (paragraph and table), multiline plain-text control, drop-down choices/selection, and table row/cell wrappers; explicit IDs are shown. Generated template also updates a cached plain-text control by tag while preserving bold. |
| 07 Images | PNG/JPEG/GIF/BMP/TIFF; density-derived/native/zero-DPI sizes; width-only, height-only and two-dimensional transforms; accessibility title/description/name; byte deduplication; filesystem path and async bytes/deferred transformation/alt text. `type` is an ignored hint, not an image converter. Topic 07 also labels a cropped, rotated, flipped inline picture and floating pictures with page/margin offsets, square wrapping/distances/placement flags or tight wrapping with explicit contour. |
| 07 Breaks | Line/textWrapping/page/column variants with before/after labels. Literal tab/newline and explicit Tab/Break are shown separately. |
| 07 Charts | One workbook-free inline column series (North 8, South 13.5, West 5). |
| 07 Equations | A stacked 1-over-2 Office Math fraction between ordinary text runs. |
| 07 Shapes | A standalone 144-by-48-point inline DrawingML text box with plain multiline text, Arial 12 pt and explicit bold=false, without geometric fill/outline; this is not a rich WordprocessingML text-box story. A separate floating text box places plain text 220 pt from the margin and 12 pt below its paragraph, with square wrapping and a 6 pt left gap. The inline sample labels a solid blue rectangle with 14.25-point white Arial text, explicit bold=false, italic=true, horizontal centering, bottom anchoring and a blank middle line; the solid green ellipse has an outline but no text body. The shape samples do not claim text fitting or manually verified Office placement. |
| JavaScript authoring | The [named Node/browser report](../javascript/README.md#runnable-report) supplies the labeled centered paragraph, rectangular table with plain and rich cells (formatted runs, a tab, external link, line break, and nested table), and sized inline PNG with alt text. The standalone report exercises `generateDocx` and is compared byte for byte across Rust, Python, Node, and browser. The standalone legacy report demonstrates the equivalent string and block-based cell records. The full catalog also uses named factories to build programs for snapshot resolution, template rendering and editing. |
| 08 Authoring | Ready/lazy/async values; named property references and explicit Deferred; true/false conditions with an excluded producer that would fail if run; immutable resolved block/inline reuse; repeated snapshot renders must match. |
| 09 Sections | All five break kinds; portrait/landscape; page dimensions/margins; two columns/spacing/separator; page-number start/format; all four vertical alignments; title-page true/false; section bidi/gutter-side true/false independent of text. Samples label all three line-number restart modes, preservation/removal of prior settings, paragraph suppression enabled/disabled, independent header/footer edge distances, mirrored margins, disabled top gutter, page-border edges/offset/display and all four grid modes with line/character pitch. Paragraph snapping is enabled, run snapping disabled; contextual spacing is on and mirrored paragraph indents are off. |
| Header/footer stories | Default/first/even headers and footers, title-page selection, header image/link and PAGE/NUMPAGES footer caches, all visibly labeled. |
| Generation/check scripts (nonvisual) | Explicit Transitional profile/read budgets; template loading; bytes/path save; fixed metadata; OPC relationships/validation; asset deduplication; untouched opaque theme-byte retention. Rust and JavaScript additionally demonstrate caller-owned-byte compilation and package plan inspection/validation. Python's optional `to_docx` convenience uses the same bytes; verification independently opens them with python-docx without resaving. |

The `09 Sections` page-border declaration is exercised in isolation by the
[experimental page-border fixture](../crates/rocx-layout/tests/fixtures/page-borders.md).
The sectioned layout queries are `page_borders` (Rust), `page_borders_json`
(Python), and `pageBorders` (JavaScript). The full `09 Sections` authoring
catalog still contains unsupported layout features; the fixture does not
claim that it opens.

Use `ImportedDocument::preview_transaction` in Rust, `ImportedDocument.preview`
with `table_insertions=` and `header_images=` in Python, or `imported.preview`
with `tableInsertions` and `headerImages` in JavaScript. The preview reports body
and header changes separately and produces one DOCX. Targets must come from the
original snapshot. Duplicate operations of the same kind at a target and shared
edits that collide on a physical source header are rejected. Distinct local edits
may fork the same original header independently; an adjacent local edit takes
precedence over restoring inheritance at its section. Failed batches return no
preview and leave the source unchanged.

The catalog also previews first-page header images in both scopes. Select a
`stories()` entry with `kind == SectionStoryKind::Header` and `variant ==
HeaderFooterType::First`, then pass its `anchor` to `HeaderImageEdit` in Rust;
in Python select `document.stories` with `kind == "header"` and `variant ==
"first"` and pass `story.anchor` to `HeaderImageEdit`; in JavaScript select
`imported.stories()` by `view.kind === "header"` and `view.variant ===
"first"`, then pass `story.view.anchor` to `previewHeaderImage`. These are
reference slots, not a claim that a particular page displays the story.

The edited catalog patches the first physical cell of the inserted table to
vertical center after reopening. Rust uses `preview_with_cells` with
`CellAlignmentEdit`, Python uses `preview(..., cell_alignments=[CellAlignmentEdit(...)])`,
and JavaScript uses `preview({cellAlignments: [...]})`. The target is the new
snapshot's table anchor plus physical row and cell indices.

All three catalogs also preview appending a blank row to that original table:
Rust `TableOperation::InsertRow(1)`, Python `TableStructureEdit.insert_row(anchor, 1)`,
and JavaScript `{target: anchor, kind: "insertRow", index: 1}`. The reopened
preview has two rows. See [structural table edits](../docs/EDITOR-PARITY.md#structural-edits-to-a-direct-body-table)
for the physical cell and logical column operations and merge guards.

The layout sample previews `TableOperation::Layout(Some(TableLayout::Autofit))`,
`TableStructureEdit.layout(anchor, "autofit")`, or
`{target: anchor, kind: "layout", value: "autofit"}`. Reopening confirms the
layout changed from fixed to autofit while both grid columns remain 2160 twips.
The independent property sample then clears only the second original grid
width with Rust `TableOperation::Property` at `TableSite::Column(1)`, Python
`TableStructureEdit.patch_property(target, "width", None, column=1)`, or JS
`{target, kind:"patchProperty", field:"width", column:1, source:null}`. Both
columns remain, and `properties["layout"]["type"]` still reads `"fixed"`.
The physical-owner sample finds the nested fixed-width table by depth `1`
and its single 1440-twip grid column, clears its layout and reopens it by
path. Rust/Python use `part_tables` and `edit_part_tables`; JavaScript uses
`partTables` and `editPartTables`. See [physical-story targets](../docs/EDITOR-PARITY.md#nested-and-physical-story-tables).

For the run-text output Rust passes `ParagraphInsertion` to
`EditBatch.paragraphs` in `preview_edits`, Python passes `paragraph_insertions=[ParagraphInsertion(...)]`
to `preview`, and JavaScript uses `preview({paragraphInsertions: [{target, paragraph}], ...})`
alongside the run-text replacement. The insertion report gives the original
anchor's body index. Inserted content follows the same inline and style
restrictions as inserted tables. A paragraph and table cannot be inserted at
the same anchor in one batch.

The batch also passes Rust `ResourceEdit::{CoreTitle, CoreSubject, DefaultAlignment, AbstractStart}`,
Python `resources=[ResourceEdit.core_title(...), ResourceEdit.core_subject(...), ResourceEdit.default_alignment(...),
ResourceEdit.abstract_start(...)]`, or JavaScript `resources` entries of kind
`coreTitle`, `coreSubject`, `defaultAlignment`, and `abstractStart`. See [resource editing](../docs/EDITOR-RESOURCES.md)
for clearing, absence, and shared-numbering semantics.

The same batch reads the 11-point run default, sets default bold to explicit
false, clears paragraph space-after, and changes the document footnote start
to 5. Rust uses `document_defaults()` and `ResourceEdit::Default`; Python uses
`document_defaults` and `ResourceEdit.document_default(field, value)`; JavaScript
uses `documentDefaults()` and `{kind: "documentDefault", field, value}`.

In the same run-text sample the reviewer and manager are set with Rust
`ResourceEdit::Metadata`, Python `ResourceEdit.metadata`, or JavaScript
`{kind: "metadata", field, value}`. `Reviewed` is explicitly false through
`ResourceEdit::CustomProperty`, `ResourceEdit.custom_property`, or
`{kind: "customProperty", name, value}`. The parity checker reopens the
document and verifies each value in its own package part.

In the same sample, the ranged paragraph receives list instance **9049**, linked
to abstract **9048**, with a Roman label replacement and a separate start of 6.
The new numbering style `Reviewed List` owns that instance, and the abstract's
reciprocal `styleLink` identifies `ReviewedList`. The preview sets the core
subject to `Imported resource edits` alongside the other metadata and defaults edits.
The Rust `NumberingEdit::{AddAbstract, AddInstance, InstanceLevel, InstanceStart, Paragraph}`,
Python `ResourceEdit.{add_abstract, add_instance, instance_level, instance_start, paragraph_numbering}`
and JavaScript `addAbstract`, `addInstance`, `instanceLevel`, `instanceStart`,
`paragraphNumbering` forms produce the same `.run-text.docx`.
The same artifact replaces the levels in abstract 102, updates level 0 in
abstract 103, relinks instance 64 to the style-owned abstract 100, and
replaces instance 65 and its overrides.
It also assigns the list to a direct comment paragraph. The spellings are
Rust `ReplaceAbstract`, `AbstractLevel`, `RelinkInstance`, `ReplaceInstance`,
`StoryParagraph`; Python `replace_abstract`, `abstract_level`, `relink_instance`,
`replace_instance`, `story_paragraph_numbering`; and JavaScript `replaceAbstract`,
`abstractLevel`, `relinkInstance`, `replaceInstance`, `storyParagraphNumbering`.
It adds a paragraph-style level to the locally owned abstract 100. The view
(`numbering_catalog()` / `numbering_catalog` / `numberingCatalog()`) reads the
typed level, the reciprocal `CatalogBullets` link to instance 61, and the
separate level-free alias 101. The edited catalog sets the `Comments` /
`comments` metadata alias and independently reopens the stored description.

Separately, all three catalogs preview removal of the labeled single-text body
run in memory: Rust `preview_with_run_removals`, Python
`preview([], run_removals=[anchor])`, JavaScript `preview({runRemovals: [anchor]})`.
The catalogs also inspect direct italic, combine an italic toggle and a size/font
patch on one run, and stage an insertion after a hyperlink:
Rust `preview_with_inlines` with `InlineEdit`/`InlineAction`, Python `inline_edits`
with `InlineEdit.set_toggle`/`insert_after`, JavaScript `inlineEdits` with
`setToggle`/`insertAfter`. Rust uses `InlineAction::SetToggle(RunToggle::Italic, Some(true))`.
The second edit is Rust `InlineAction::PatchFormat`, Python `InlineEdit.patch_format`,
or JavaScript `kind: "patchFormat"`. It sets 12.5 points and clears the East Asian
font selection. The installed editor oracle also updates character style, color,
underline and script properties, clears a language hint and compares the resulting
DOCX bytes. A separate inline batch clears direct bold and replaces a run
with an external hyperlink and verifies its relationship and exact package bytes.

Removal rejects opaque or unsafe run markup.

All three catalogs insert and inspect a labeled PAGE cache, patch the
neighboring hyperlink's tooltip, and wrap the labeled run and link in bookmark
`CatalogEditorRange`. See [field and link calls](../docs/FIELDS.md#editing-an-imported-field-or-link)
and [paired range calls](../docs/RANGES.md#imported-body-ranges) for the three
spellings. The installed-consumer `fieldsRanges.docx` oracle additionally moves
a comment pair across paragraphs, crosses it with a bookmark and replaces a
simple field by a complex one before patching its instruction.
In the entry-story catalog, the “Review link” child run in each ordinary note
and comment is formatted at 13.5 points with Rust `edit_run_format`, Python
`edit_run_format`, or JavaScript `editRunFormat`, naming the entry's part.
The installed `formatOwners` oracle exercises the same call on a linked run
containing text, a tab, a drawing and a nonbreaking hyphen in a body cell and
in shared header/footer parts.

The header-source catalog also previews seven block edits independently using
the first paragraph of the inherited section. Rust uses `preview_blocks` and
`BlockEdit::{Replace, Remove, ReplaceSection, KeepWithNext, ParagraphFlag, SectionFlag, SectionType}`. Python passes
`BlockEdit.replace`, `.remove`, `.replace_section`, `.keep_with_next`, `.paragraph_flag`, `.section_flag` or `.section_type` in
`preview([], block_edits=[...])`. JavaScript uses `preview({blockEdits: [...]})`
with `kind` equal to `replace`, `remove`, `replaceSection`, `keepWithNext`, `paragraphFlag`, `sectionFlag` or `sectionType`.
See [the editor inventory](../docs/EDITOR-PARITY.md#body-block-edits) for target rules.

The same labeled header-source sample independently patches paragraph space
after to 180 twips and the second section's grid pitch to 360 twips. Rust uses
`preview_layout` with `LayoutEdit::Paragraph` / `Section`; Python uses
`preview_layout` with `LayoutEdit.paragraph` / `.section`; JavaScript passes
`{target, field, value}` records to `previewLayout`. All three reopen the
output and inspect the section's `layout` map.

Alternative aliases/builders, failed-input diagnostics, cancellation, cycle
rejection, hostile ZIP budgets, relocated namespaces and arbitrary opaque
extensions have dedicated tests; invalid structures do not belong in a visual
catalog. Lower-level Rust identity/measurement helpers support authoring and
packaging but have no separate visual effects. This covers the currently
documented authoring surface, not every possible raw field, number-format or
language string.

## Viewer caveats

- Open any final file: the initial packages are byte-identical. Saving or
  updating fields in a viewer normally changes them; keep untouched originals.
- This intentionally spans many pages. Even/odd section breaks may insert blank
  pages; exact heights can clip text; vertical text/shaping/font fallback depends
  on installed fonts and the viewer.
- Fields, page numbers, list labels and TOC layout are not calculated by this
  library. Update fields if desired, but preserve an original.
- Table defaults still enable first-row/first-column and horizontal banding, not
  last-row/last-column or vertical banding. Topic 05 now uses explicit TableLook
  controls to enable all six requests. The viewer still decides conditional
  precedence and visible layout; the library does not compute effective styles.
- `rtl_gutter` requests placement, not a gutter amount. Section bidi, paragraph
  bidi, run RTL and cell text flow remain independent.
- Light theme colors may be invisible on white; their labels stay uncolored.
- Schema/byte checks are not a manual rendering result.

## Maintenance contract

**Imported styles sample.** All three catalogs add “Catalog Imported Child”
based on “Catalog Base” and patch the base's italic property in one preview.
The installed editor fixture also replaces and removes unused custom definitions
and compares the complete output with the native oracle. See the
[three-binding style edit contract](../docs/EDITOR-PARITY.md#imported-style-edits).

Every new feature must update the three catalog programs, this inventory, the machine
inventory when APIs change, and independent `tools/check_examples.py` coverage
assertions before being marked complete. Keep descriptions visible/literal and
timestamps/assets/declaration order aligned.

`test_all_features.py` runs Rust and Python and checks exact ZIP equality, expected
loaded content, container-only mismatch and removed-feature negative controls.
`test_standards.py` validates the complete catalog with official schemas and
bad border/conditional-order mutations. `tests/showcase.rs` runs the Rust catalog
without Python and checks combined property order. Nothing is normalized,
unpacked/repacked or rewritten before byte comparison; ZIP diagnostics are only
used after a failure.
