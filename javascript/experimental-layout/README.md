# Experimental browser layout

Checkout-only prototype, not an export of `rocx-docx`. Its Cargo workspace
builds the same editor Rust adapter plus layout exports into one web Wasm
module. The npm workspace and packed-source replay do not depend on it.

From the repository root, with `wasm32-unknown-unknown` and the matching
`wasm-bindgen-cli` 0.2.130 installed:

```sh
manifest=javascript/experimental-layout/Cargo.toml
scratch=$(mktemp -d /tmp/opencode/rocx-layout.XXXXXXXX)
trap 'rm -r -- "$scratch"' EXIT

cargo build --locked --release --manifest-path "$manifest" \
  --target wasm32-unknown-unknown --target-dir target
wasm-bindgen --target web --out-dir "$scratch/pkg" --out-name rocx \
  target/wasm32-unknown-unknown/release/rocx_js_experimental_layout.wasm
printf '{"type":"module"}\n' > "$scratch/package.json"

font=crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf
cargo run --locked --quiet --manifest-path "$manifest" --target-dir target \
  --example fixture -- "$font" > "$scratch/fixture.json"
node javascript/experimental-layout/test.mjs "$scratch/pkg/rocx.js" \
  "$font" "$scratch/fixture.json"

# Optional declaration check with TypeScript 5.9 or newer:
cp javascript/experimental-layout/types.mts "$scratch"
tsc --noEmit --strict --module nodenext --lib esnext,dom "$scratch/types.mts"
```

Serve `rocx.js`, `rocx_bg.wasm` and the supplied font over HTTP. The generated
`rocx.d.ts` declares the layout classes and page buffers.
`session.paintPageSvg(snapshot, pageIndex)` consumes an existing physical
snapshot created by that session and returns a self-contained SVG. It throws
an `Error` with a renderer category in `name` (e.g. `PageOutOfRange`,
`ForeignSnapshot`, `UnsupportedLayer`). Direct RGB body glyph colors,
solid underlines and page-local fixed-grid table cell ink are included.
Supported hyperlink glyphs are ordinary body ink. The SVG never includes
link targets or interaction regions; inspect those with `snapshot.pageLinks`.
See the [paint profile and native example](../../crates/rocx-render/README.md)
for the scope.
Run the [standalone Firefox consumer check](../../docs/RENDERER-LAYERS.md#cross-target-consumer-check-67)
for native/Wasm geometry, renderer diagnostics, and decoded ink parity.

For example, from a browser module or module worker:

```js
import init, { ExperimentalLayoutSession } from "./pkg/rocx.js";

await init();
const font = new Uint8Array(await (await fetch("./demo.ttf")).arrayBuffer());
const pt = (points) => points * 64;
const session = new ExperimentalLayoutSession(font, pt(12));
try {
  const snapshot = session.layoutPages(["First paragraph", ""], {
    width: pt(360), height: pt(480),
    left: pt(36), right: pt(36), top: pt(36), bottom: pt(36),
    spaceBefore: 0, spaceAfter: pt(6),
  });
  try {
    const firstPage = snapshot.page(0);
    if (firstPage?.rows.length) {
      const [, , x, top] = firstPage.rows;
      const hit = snapshot.hitTest(0, x, top);
      const caret = hit && snapshot.caretBox(hit, "downstream");
      console.log(firstPage, hit, caret, snapshot.reuse);
    }
  } finally {
    snapshot.free();
  }
} finally {
  session.free();
}
```

`layoutPages` uses font metrics for the height and baseline of each row. Add
each row's `x` and `baseline` to the glyph's line-relative `x` and `y` before
painting. `hitTest(page, x, y)` takes page-relative coordinates;
`caretBox(point, affinity)` resolves a scalar point to a row box, choosing
the upstream or downstream row at a shared wrap boundary.
`selectionRects(anchor, focus)` returns page-local rectangles in document
order for either selection direction. Coordinates use 1/64 pt; source
offsets count Unicode scalars, not UTF-16 code units or DOCX edit anchors.

`hitPosition(page, x, y)` also preserves the visual side of a soft wrap.
Pass its result to `moveCaret(position, direction)`, where `direction` is
`left`, `right`, `up`, `down`, `lineStart`, or `lineEnd`. Vertical moves
remember `preferredX` even across short rows. A hit or move with no
destination returns `undefined`. Positions carry a revision and snapshot ID;
`moveCaret` rejects positions from another snapshot instead of moving
them against different text. Only use positions within the Wasm instance
that produced them.

`plainSection(docxBytes)` returns `{ paragraphs, spec }` for use with
`layoutPages` on the supported single-section, single-column plain DOCX
profile. It rejects unsupported direct content rather than skipping it, but
does not resolve inherited styles or settings. Supply the font and size
when creating the session. The adapter produces layout input, not a
guarantee that a scalar range is editable.

Use `session.openPages(docxBytes)` instead when editing. The returned handle
owns the original source and has its own `revision` and `spec`. Its
`geometry()` method returns a physical snapshot for that same revision;
free both handles when finished, in either order. To insert at a page
point, call `opened.previewInsert(page, x, y, text)`. To edit a nonempty
scalar selection within one editable paragraph, call
`opened.previewReplace(anchor, focus, text)` with `{ paragraph, offset }`
endpoints; use `""` for deletion. Both methods return new DOCX bytes and
leave the original opening unchanged. They reject unpaired UTF-16
surrogates instead of replacing them. Choose a preview by reopening its
bytes for a fresh revision. A visible hit does not guarantee editability:
for example, text in a paragraph with a hard line break can be hit but not
edited by these methods.

`openPages` supports direct left, center, or right alignment and fixed
before/after paragraph spacing in the supported profile; `plainSection`
remains the plain-text projection.

For repeated edits without encoding or reopening a DOCX, call
`session.openWorkingPages(docxBytes, paragraph)`. The draft exposes `spec`,
the zero-based `paragraph`, and `geometry()`. Call
`draft.apply(session, anchor, focus, text)` with visual positions from the
current geometry. A changed edit returns a caret in the new geometry; fetch
it with `draft.geometry()`. A no-op returns `undefined` and retains the
current geometry. Edits reject positions from old snapshots and unpaired
UTF-16 surrogates. Only a single eligible paragraph can be edited.

`draft.exportDocx(currentGeometry)` returns DOCX bytes without rebasing the
draft. `draft.cancel(session, currentGeometry)` restores the original text
and publishes fresh geometry, invalidating the previous positions.
`draft.sourceParagraphs(currentGeometry)` returns source-order paragraph
strings, including empty paragraphs and authored line breaks but not soft
wraps. All three methods
accept any live handle from the active revision. Free the draft and its
geometry handles separately when done; old geometry remains readable.

`openSizedPages` and `openSizedWorkingPages` opt into the guarded inherited
and direct Latin-size profile. The session still supplies one pinned face.
The sized draft keeps the original single run's effective size across edits.

`openSizedSectionPages` supports the guarded direct tab profile, including a
single decimal stop with `w:decimalSymbol` explicitly set to `.` and one
ASCII digits-period-digits field per tabbed hard row. The tab is selectable
without being a glyph; tabbed paragraphs are not preview-editable. See the
[shared Rust/Python/Wasm profile](../../crates/rocx-layout/README.md) for
the rejection rules.

For direct face selection, create a session with
`ExperimentalLayoutSession.withDirectFonts(primaryName, primaryBytes,
alternateName, alternateBytes, fontSize)` and call `openDirectFontPages(bytes)`.
Each paragraph uses one of the supplied faces. `geometry.paragraphFontSlot`
returns its slot (`0` for primary, `1` for alternate). Glyph IDs are face
local: use the packed `glyphSlots` array (one slot per glyph), index
outlines by `(slot, glyph ID)`, and scale using that face's units per em.
The existing packed record strides are unchanged. This single-section
profile resolves validated document defaults, paragraph style ancestors,
and direct run overrides. It does not do fallback, theme resolution, or
mixed-face lines.

For the separate locked control profile, call `withWeightPair(book, bold)`
with the exact fixture font pair and `openWeightPairSectionPages(docx)`.
Only the control's stored text can select bold; its whole paragraph is
read-only. The names in Rust and Python are `with_weight_pair` and
`open_weight_pair_section_pages`. See the
[shared profile requirements](../../crates/rocx-layout/README.md#pinned-locked-control-profile).

For one guarded fixed-grid table, call `openWeightPairTablePages(docx)` with
the same pinned session; Rust and Python call `open_weight_pair_table_pages`.
Read face-local IDs and `font_slot` from `pageTableRows` cell glyphs. Cell
scalars stay out of body caret, selection and edit positions. `pageStory`
exposes supported Book-face margin stories without adding body hits. This is a
[separate profile](../../crates/rocx-layout/README.md#pinned-regularbold-table-profile),
not an extension of either the locked-control or named-face opener.

With the same named session, `openDirectFontSectionPages(bytes)` resolves
ordinary body paragraphs across single-column `NextPage` sections. It
returns the sectioned handle below; use `pageMetrics` for the sheet extent
and `glyphSlots` for body ink. Its read-only `pageStory` header and footer
layers use only the primary face, including for empty paragraphs. They use
the same first/even/default selector as `openSizedSectionPages`. The named
profile still rejects tables, lists, rich inlines and odd/even section starts.
Unknown effective faces and missing glyphs never fall back to the primary
face.
The sectioned opening alone allows explicit inherited East Asian and
complex-script font names alongside the equal Latin pair for paragraphs
with printable ASCII text and ordinary line breaks. It never selects or
loads those other slots. Font hints and script routing stay guarded.
The one [guarded inherited language tuple](../../crates/rocx-layout/README.md)
passes active `en-US` to shaping and can affect wrapping in the body and
margin stories; it does not enable spell checking or dictionary hyphenation.
The same opening accepts one inherited minor-Latin theme tuple for
printable ASCII. It requires a relationship-selected literal family and
matching family metadata in the supplied face bytes. The shared
[named sectioned profile](../../crates/rocx-layout/README.md) defines the
exact tuple and guards; there is no fallback.

For a guarded DOCX with `NextPage` sections, `openSizedSectionPages(bytes)`
returns a source-bound handle without a document-wide `spec`. Query
`geometry.pageMetrics(index)` for each sheet's section ordinal and `spec`.
`geometry.pageNumberLabel(index)` returns the logical number and its
formatted label without changing the physical page index. It does not
evaluate `PAGE` fields; parity blanks have no label.
Bare simple and complex `PAGE` and `NUMPAGES` in this opener can display clean, explicitly
locked plain caches as read-only body text. The label and page count do not
replace saved cache text.
Direct clean simple and complex `AUTHOR`, `TITLE`, and `SUBJECT` likewise
display their saved text without consulting the package's core properties.
`geometry.pageLineNumbers(index)` returns separate decimal gutter ink for
eligible single-column `NextPage` openings. Labels have page-local origins
and baselines and have no body hits or edit offsets. An unpainted sheet
returns `[]`; a missing sheet returns `undefined`. `paintPageSvg` draws
these labels using the same primary face as native SVG.
The handle has the same native one-shot preview methods as `openPages`;
working drafts remain restricted to one section.
The guarded equal-width two-column profile returns ordinary sheet geometry
from this same opener. Rows remain in source order, so hit and selection
methods work across columns without adding source offsets. A gutter click
returns no text hit, including on a generated rule. Use
`geometry.pageColumnSeparator(index)` to read that rule in 1/64 pt.
See the
[Rust and Python spellings and supported limits](../../crates/rocx-layout/README.md).

A guarded final inline page-break run moves the following paragraph without
adding text offsets. Its source paragraph is selectable but read-only;
preview edits to the following paragraph preserve the break.
Direct clean `DATE` and `TIME` fields, including the guarded complex form,
paint their stored plain text without evaluating instructions. Only the
cache contributes field offsets, and the entire source paragraph stays
read-only.
Direct unbound plain-text controls can also display one unformatted
multiline run; each ordinary line break contributes one scalar. The
whole paragraph stays selectable but read-only regardless of the
stored control lock.

Eligible left-aligned body paragraphs support explicit left, center and right
tab stops. A tab contributes one selectable scalar and no glyph. Center and
right stops anchor the following field's shaped midpoint and end. The
sectioned opener rejects overlaps, fallback, leaders and tabbed soft wraps.
See the [shared layout contract](../../crates/rocx-layout/README.md).

Direct `start` alignment with an explicit false `w:bidi` in the same body
paragraph maps to physical left alignment, including in guarded break pairs.

Direct justified Latin body text uses the same page buffers and hit APIs.
Paint the reported glyph origins: eligible interior spaces are already
expanded on soft wraps. Hard-ended and final lines retain their natural widths.

The single-section `openSizedPages` and `openSizedWorkingPages` profiles
accept explicit direct `auto` paragraph line spacing of 1× or more. The
multiplier changes row reservation and pagination, not glyph wraps or caret
bounds. Other profiles retain their existing spacing guards.

`geometry.isParityBlank(index)` distinguishes a generated odd/even section
padding sheet from an authored sheet, including a table-only sheet.
Padding has preceding-section metrics but no text, stories or hit regions.

`geometry.pageStory(index, "header" | "footer")` returns an optional
read-only layer with physical part identity, inheritance, and packed
geometry. Story rows have page-local coordinates but separate story-local
paragraph and line indices. Their x origins include direct left, center or
right paragraph alignment within the effective section's margins.
Paint them separately from `geometry.page`;
body hit testing and edits do not target them.
With `openSizedSectionPages` (Rust/Python `open_sized_section_pages`),
clean simple `AUTHOR`, `TITLE`, and `SUBJECT` caches and explicitly locked
simple `PAGE` and `NUMPAGES` caches in the selected story paint their
saved result rather than evaluating the field.

`geometry.pageListLabels(index)` returns generated decimal, Roman, alphabetic, and literal bullet labels
with page-local origins and label-relative glyphs. Existing sheets with
no labels return `[]`; a missing sheet returns `undefined`. These labels
are separate from body hit testing, selections, and text previews.
`openSizedSectionPages` accepts cumulative direct decimal templates with up
to nine levels when each nested item follows its current ancestors. Rust
and Python use `open_sized_section_pages`.
A single-level decimal instance can start at its positive level-0
override without changing labels from other instances or body placement.

Those same openers accept an explicit positive `w:defaultTabStop` pitch
for plain unindented paragraphs without a direct stop list. Tab gaps are
selectable source spans, not paint. Rows that need wrapping stay guarded.

With a pinned Book/Bold session, `openWeightPairFormatRevisionPages(bytes)`
uses the current direct weight of one run, ignoring its stored prior
weight. The tracked paragraph is selectable but read-only. Rust and
Python use `open_weight_pair_format_revision_pages`.

`geometry.pageEllipses(index)` returns the page-local bounds and RGB fill
of guarded standalone inline ellipses, or `[]` when the sheet has none.
These are separate from embedded media and body text positions. Rust
uses `page_ellipses`; Python uses `page_ellipses_json`.

`geometry.pageFractions(index)` returns guarded standalone stacked
fractions as atomic page-local boxes, with two operand glyph arrays and
a relative rule. It returns `[]` on a page without fractions and
`undefined` for a missing page. Fractions expose no body hit or caret.
Rust uses `page_fractions`; Python uses `page_fractions_json`.

`geometry.pageCharts(index)` reports the guarded column chart box, plot,
zero line, ticks and positioned labels; nested geometry is box-relative
in 1/64 pt. Bars are absent for zero values. It returns `[]` for an
empty page and `undefined` for a missing page. Rust uses `page_charts`
and Python uses `page_charts_json`. The boxes are not body hits.

`geometry.pageLabeledShapes(index)` reports the declared box, RGB paint
and centered label of supported inline rectangles and ellipses.
The label is box-relative in 1/64 pt and is not a body hit. Rust uses
`page_labeled_shapes`; Python uses `page_labeled_shapes_json`.

`geometry.pageTextBoxes(index)` reports supported standalone
DrawingML text boxes and box-relative line baselines. Rust uses
`page_text_boxes`; Python uses `page_text_boxes_json`. The placed
text has no body hits. The `floating` flag identifies the supported
page-relative `wrapNone` box; it does not change body flow.

`geometry.pageTableRows(index)` reads fixed-grid table row geometry.
Each cell contains page-local row coordinates and its own line geometry;
table-only sheets have an empty body row buffer. Existing pages without
tables return `[]`; missing pages return `undefined`. Cell text is not
included in body hit testing or editing.
Row fragments retain the original `row` index and report the half-open
visual band range `fragment_start`/`fragment_end`. Each cell row's `line`
indexes that cell's fragment-local `lines`; an exhausted cell still occupies
its grid slot but has no lines to paint.
Repeated leading header rows retain the original `row` index and are
identified by `repeated_header`.
Each cell's `row_span` is one for an ordinary cell, the covered row count
for a vertical restart, or zero for an empty continuation.
Direct positive exact heights set the bounds of an atomic row without
changing the cell positions. The opening rejects rows that would clip cell
content or margins, and tables that combine exact heights with splitting,
repeated headers, or vertical merges.

`geometry.pageGlyphColors(index)` returns direct RGB overrides as
`{row, start, end, rgb}`. Use the half-open glyph offsets in each
body row's existing glyph stream. The query does not affect positioning;
unmentioned glyphs use the renderer's default color.

`geometry.pageLinks(index)` returns the read-only rectangles of guarded
external inline hyperlinks with body paragraph and scalar coordinates. A wrapped
link can return several rectangles. The demo marks the regions without
creating navigation targets.

`geometry.bookmarks()` copies guarded body bookmarks in source order as
`{name, paragraph, start, end}`. The half-open scalar ranges can be passed
to ordinary caret and selection queries even if they wrap onto another sheet.
The markers are not painted, and bookmark paragraphs are read-only. See
the [Rust and Python spellings](../../crates/rocx-layout/README.md).

`geometry.bookmarkLinks()` returns direct same-document body links as
`{paragraph, start, end, target}`, with a bookmark-range record in `target`.
When `target.start === target.end`, use that point as the destination caret;
there is no destination selection to paint.
Use ordinary caret and selection queries for the source or destination
endpoints. The links add no rectangles to `pageLinks`, link paint, or
navigation, and their source paragraphs are read-only.

`geometry.pageImages(index)` returns atomic PNG/JPEG placements with their
original body slot, declared size, and canonical `mime_type`.
`geometry.imageBytes(partName)` copies the corresponding original embedded
bytes. The older `geometry.imagePng(partName)` returns bytes only for PNGs.
This layer does not add text rows or caret stops.

`geometry.pageUnderlines(index)` returns solid underline segments with
page-local coordinates and source scalar ranges. A `null` RGB value
uses the renderer's ordinary text color.

`geometry.pageFootnoteJson(index)` returns JSON for the note band and its
separately positioned body marker, or `undefined` if the sheet has no
note. Ordinary hard breaks add note-local rows, not editable body scalars.
Neither the band nor the marker introduces body caret stops.
`geometry.pageFootnotesJson(index)` returns all note bands in body
reference order (`"[]"` on a sheet with no notes).

`geometry.pageBorders(index)` returns physical single/dashed RGB border
bands in 1/64 point, with `behind` selecting the background or foreground
paint layer. Borders do not add hit regions or change body pagination.
An unpainted sheet returns `[]`; a missing index returns `undefined`.

The fixed-line grid remains available as `layout(paragraphs, width,
linesPerPage)` and `hitRow(page, row, x)`. Both kinds of snapshots can
outlive the session and share its revision sequence. `page(index)` copies
one page into owned, packed typed arrays: `lines`, `glyphs`, `carets`,
`glyphSizes`, `lineSizes`, and, for physical pages only, `rows`. The two
size arrays use 1/64-point units and keep the packed record strides unchanged.
Transfer them to a main thread if needed;
they remain valid after `free()`. No rendering backend is included.
