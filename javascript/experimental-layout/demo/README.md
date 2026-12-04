# Physical layout browser demo

Checkout-only example, not an npm export. It lays out a fixed text sample in a
module worker using the experimental Wasm API. Click a row for a scalar caret,
drag across rows and pages for selection, or switch the title to reflow in the
same session.

The fixed text, working-text, styled, and multi-section fixtures display
SVG images painted by Wasm in the worker, including direct run colors and
solid underlines, guarded page borders, and validated inline PNG/JPEG/static GIF/BMP/TIFF.
The fixed-grid, horizontal span, repeated-header, vertical merge, and split-row
table fixtures also use this path. Fixtures with unmatched layers, such as link
rectangles or alternate font faces, explicitly use the JavaScript reference
painter. A Rust painter failure on the image path is reported rather
than installing partial ink. The image and the interactive SVG overlay are
separate: hit-testing, caret movement, and selection do not repaint the image.

On the Wasm path, the demo reserves each page's footprint at its own aspect
ratio. It requests pages in the window's vertical viewport first, then up to
two neighboring pages on either side. The window holds at most eight ink
images and four paint/decode requests at a time. Scrolling out of that range
removes the image but keeps the page and its hit/selection overlay in place.
Returning to an evicted page requests fresh ink. When more than eight pages
fit on screen, only the first eight visible pages get ink. Pointer hits on
an SVG page still wait for its image to decode. The reference painter remains
eager. These are count limits for the SVG path, not limits on browser
image-cache bytes, layout storage, or the number of overlay nodes.

To try editing, choose **Open or reset DOCX sample**. Click into the first
paragraph and type directly on the rendered page. Drag or use Shift with
an arrow key to select text. Typing or plain-text paste replaces the selection;
Backspace and Delete remove it, or erase one grapheme at a collapsed caret.
Arrow keys and Home/End move the caret. You can also use the separate text
field and **Apply edit**. **Discard draft edits** restores the original text
in the current opening. **Download current DOCX** exports the draft for the
revision visible at click time.
Reopening starts from the original fixture. Only the designated paragraph
in each editable sample can change. Paste ignores HTML and sends the plain text
unchanged; the draft rejects unsupported text, including paragraph breaks.
When the editor is focused, Ctrl+C (Command+C on macOS) copies the current
rendered selection as plain source text in either editable sample. Layout
wraps and page edges add nothing; real paragraph boundaries become one LF
each, and authored line breaks stay intact. A collapsed caret, active
composition, or selection awaiting a worker reply does not write the
clipboard. The fixed and rich read-only samples do not support document
selection copy. Cut, undo, paragraph splits and merges, and arbitrary
uploads aren't supported.

For the editable samples, **Document source text** after the page stack
provides ordinary HTML paragraphs in source order, independent of SVG ink
and viewport eviction. It reflects the last accepted draft revision and
includes paragraphs that cannot be edited. The decorative pages are hidden
from assistive technology while this source region is available; the native
input and editing controls remain exposed. The region is read-only, is not
a second editor, and is not a transcript for rich layouts.

The browser focuses a native text control positioned at the rendered caret.
The worker still owns the selection, edits, and export revision. Browser
composition updates are not painted on the page or written to the draft;
only a nonempty composition commit is queued. Blurring the control, choosing
a new point, or discarding/reopening the draft abandons unfinished composition.
Paste during an active composition is ignored. The composition event path is
experimental: actual OS IME candidate placement, commit, and cancellation
have not been qualified.

Choose **Open styled DOCX sample** to see inherited 10.5 pt and direct
19.5 pt runs on the same pages. Paragraph 3 is the draft target; mixed-size
split runs are rendered but not editable. The painter uses the size attached
to each shaped glyph rather than estimating it from browser text.

Choose **Open direct font DOCX sample** to compare the same phrase, “Shared
word,” in all three body paragraphs. The first uses Layout Primary (pinned
DejaVu Sans); the next two use Layout Alternate (pinned Noto Sans derivative).
This sample is read-only, with body carets and selection still available.

Choose **Open multi-section DOCX sample** to see two NextPage sections
with different page sizes and margins. Click or drag to inspect scalar carets
and selections. This sample is read-only; it has no draft or download controls.

Choose **Open equal-column DOCX sample** to see guarded two-column rollover.
The visible separator in the gutter has no text hit. Click the right column or drag across both columns
to inspect source-order carets and selection over the same displayed SVG.

Choose **Open header and footer DOCX sample** to see both margin stories repeat
on successive pages, including the later section that inherits them. This
sample is also read-only. Only body text participates in hits and selections.

Choose **Open numbered DOCX sample** to see two independent decimal lists
interleaved with ordinary paragraphs. Only the stored paragraph text is
selectable: the labels and tab gaps do not yield scalar hits. This sample is
read-only.

Choose **Open fixed-grid table DOCX sample** to see a borderless two-column
table with wrapped cell text. Rows stay together when moving to another sheet,
including one sheet that contains only a table row. The sample is read-only,
and only the body paragraphs outside the table participate in hits and selections.

Choose **Open split table row DOCX sample** to see the same source row continue
onto a second sheet. Each sheet paints just its own cell lines; the shorter
cell remains present but empty on the second sheet. The table is read-only
and neither fragment yields a body text hit.

Choose **Open run color DOCX sample** to see direct RGB run colors in body
text. This sample is read-only; click or drag across colored and uncolored
text to inspect the same scalar carets and selections. Colors are not applied
to margin stories, list labels, or table cells.

Choose **Open hyperlink DOCX sample** to see the rectangles of a direct link
that wraps across body rows. The read-only sample uses shared SVG glyphs and
a separate inert cyan backdrop. Click and drag place ordinary body carets and
selections without following the target. The **External link actions**
panel can list destinations on one sheet. It also works with the
**header and footer links** and **linked picture** samples. Inspecting
the list does not fetch or follow a URL; activate a destination button
to open it explicitly in a separate tab.

Choose **Open inline PNG DOCX sample** or **Open inline JPEG DOCX sample**
to see a 40 × 34 pt picture on its own sheet between two text sheets. Both
samples are read-only; the picture does not yield body carets or selections.

## Build and serve

From the checkout root in Bash, with the `wasm32-unknown-unknown` Rust target,
`wasm-bindgen-cli` 0.2.130, and Python 3 on your system:

```sh
python3 tools/serve_layout_demo.py --port 8000
```

Use `python3 tools/serve_layout_demo.py --check` to build and stage without
serving. For a manual build equivalent:

```sh
(
set -eu
scratch=$(mktemp -d /tmp/opencode/rocx-layout-demo.XXXXXXXX)
trap 'rm -r -- "$scratch"' EXIT
demo=javascript/experimental-layout/demo
font=crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf
alternate_font=crates/rocx-layout/tests/fonts/NotoSans-subset.ttf
printf '%s  %s\n' ac6e1cd9abc68c06cd7a56ea128d79b55fc0af4bc0be247b9f3737bf01ee11e4 \
  "$font" | sha256sum -c -
printf '%s  %s\n' 0afd785d3eb73a66dcd69e9c9fa64426705d07b4812d6945aa60731812c5c208 \
  "$alternate_font" | sha256sum -c -
cp "$demo"/{index.html,style.css,main.mjs,layout-worker.mjs,page-presentation.mjs,editor-keys.mjs,source-selection.mjs} "$scratch/"
cp "$font" "$scratch/font.ttf"
cp "$alternate_font" "$scratch/alternate-font.ttf"
cp crates/rocx-layout/tests/fixtures/working-text.docx "$scratch/working-text.docx"
cp crates/rocx-layout/tests/fixtures/physical-font-sizes.docx "$scratch/physical-font-sizes.docx"
cp crates/rocx-layout/tests/fixtures/physical-direct-faces-alt.docx "$scratch/physical-direct-faces-alt.docx"
cp crates/rocx-layout/tests/fixtures/physical-next-page-sections.docx "$scratch/physical-next-page-sections.docx"
cp crates/rocx-layout/tests/fixtures/physical-default-page-stories.docx "$scratch/physical-default-page-stories.docx"
cp crates/rocx-layout/tests/fixtures/physical-decimal-lists.docx "$scratch/physical-decimal-lists.docx"
cp crates/rocx-layout/tests/fixtures/physical-fixed-grid-table.docx "$scratch/physical-fixed-grid-table.docx"
cp crates/rocx-layout/tests/fixtures/physical-table-row-fragments.docx "$scratch/physical-table-row-fragments.docx"
cp crates/rocx-layout/tests/fixtures/physical-direct-run-colors.docx "$scratch/physical-direct-run-colors.docx"
cp crates/rocx-layout/tests/fixtures/physical-direct-hyperlink.docx "$scratch/physical-direct-hyperlink.docx"
cp crates/rocx-layout/tests/fixtures/physical-{variant-story-links,hyperlink-picture}-linked.docx "$scratch/"
cp crates/rocx-layout/tests/fixtures/physical-inline-png.docx "$scratch/physical-inline-png.docx"
cp crates/rocx-layout/tests/fixtures/physical-inline-jpeg.docx "$scratch/physical-inline-jpeg.docx"
cp crates/rocx-layout/tests/fixtures/physical-direct-underlines.docx "$scratch/physical-direct-underlines.docx"
cp crates/rocx-layout/tests/fixtures/physical-direct-footnote-long.docx "$scratch/physical-direct-footnote-long.docx"
cp crates/rocx-layout/tests/fixtures/physical-multiple-footnotes.docx "$scratch/physical-multiple-footnotes.docx"
cp crates/rocx-layout/tests/fixtures/physical-page-borders.docx "$scratch/physical-page-borders.docx"
cp crates/rocx-layout/tests/fonts/LICENSE.txt "$scratch/FONT-LICENSE.txt"
cp crates/rocx-layout/tests/fonts/LICENSE-NotoSans.txt "$scratch/ALTERNATE-FONT-LICENSE.txt"
cargo run --locked --quiet -p rocx-layout --example font_atlas \
  -- "$scratch/font.ttf" > "$scratch/font-atlas.json"
cargo run --locked --quiet -p rocx-layout --example font_atlas \
  -- "$scratch/alternate-font.ttf" > "$scratch/alternate-font-atlas.json"
cargo build --locked --release \
  --manifest-path javascript/experimental-layout/Cargo.toml \
  --target wasm32-unknown-unknown --target-dir target
wasm-bindgen --target web --out-dir "$scratch/pkg" --out-name rocx \
  target/wasm32-unknown-unknown/release/rocx_js_experimental_layout.wasm
python3 -m http.server 8000 --bind 127.0.0.1 --directory "$scratch"
)
```

Open <http://127.0.0.1:8000/>. Stop the server to clean up the staging
directory. Wasm, the font copies, and the outline atlases
are generated or staged locally; no generated assets are checked in. See
the [pinned fonts' provenance](../../../crates/rocx-layout/tests/fonts/README.md).

## Browser smoke

Run the deterministic main-thread protocol regressions with Node 22 or newer:

```sh
node --test javascript/experimental-layout/demo/*.test.mjs
```

They exercise failed switches, stale replies, draft-edit rollback and no-op
behavior, downloads that overlap an edit, and shared outlines for body,
margin, list label, and table cell ink. Body glyph colors are checked without
changing those outlines or selection. The link-paint regression checks that
link rectangles do not replace body selection. The image regression checks
PNG-only URLs and hit handling on an image-only sheet. The face regression
uses a colliding glyph ID to check both outline deduplication and face-specific
scaling. No browser or server is needed.

The [page presentation helper](page-presentation.mjs) correlates a
`render-page` request and its `page-svg` reply by `id`, `layoutId` (opening),
`revision` (snapshot), and zero-based `page`. The worker checks the key before
painting. The main thread suspends responses during open, edit, or cancel and
only installs a decoded image if the reply still matches afterward. The
Node tests exercise that gate, including late replies and decodes after edit
or reopen, and verify that stale hit replies cannot replace overlays. A
128-page scroll-jump test checks request backpressure, priority, stale decode
suppression, eviction, and repaint without replacing page overlays.

From a checkout with the demo prerequisites, Firefox, GeckoDriver and the
test Python environment installed, run the whole check (including build,
temporary server, pointer actions and downloaded package inspection):

```sh
.venv/bin/python tools/serve_layout_demo.py --smoke
```

With the demo server running, start `geckodriver --port 4444` in another
terminal. Run the smoke from the checkout root with Node 22 or newer and a
Python environment containing `python-docx`:

```sh
PYTHON=.venv/bin/python node javascript/experimental-layout/demo/smoke.mjs http://127.0.0.1:8000/
```

Optionally set `FIREFOX_BIN` to the Firefox binary if GeckoDriver cannot find
it. `PYTHON` defaults to `python3`. The smoke checks decoded SVG ink, then
uses real pointer actions at 100% and 200% page zoom to compare both sides of a
soft wrap and cross-page selection with layout, without replacing the ink
image. It checks stale worker requests in the fixed sample. It opens the
[working-text fixture](../../../crates/rocx-layout/tests/fixtures/working-text.md),
inserts after an emoji, replaces a combining cluster, deletes text, and checks
no-op, rejection, and cancel. It downloads each state from Firefox and
independently checks text with `python-docx`, exact source and rollback
bytes, unchanged XML outside the edited paragraph, and unchanged non-main ZIP
payloads. Firefox downloads to a run-owned directory in `$HOME` so Firefox
Snap can see it; the smoke removes it on completion or failure.
It also compares direct browser typing, trusted clipboard paste and a
synthetic composition commit byte-for-byte with the matching Apply edits.
Trusted Firefox clipboard copy covers a reversed pointer selection across a
soft wrap containing a combining accent and an astral character; the HTML
source region is checked before edits, after reflow and rejection, and after
cancel. This is a browser/clipboard witness, not a screen-reader audit.
The smoke checks input focus and bounds at the rendered caret, including after
reflow and zoom. Dispatched composition events are not evidence of OS IME
behavior.
It also checks the multi-section fixture's distinct visible SVG page bounds
and uses a real pointer to hit and select text on the later section's page.
The PNG fixture also checks that eviction and repaint preserve the dimensions
and identity of the hit overlay.
For the [header and footer fixture](../../../crates/rocx-layout/tests/fixtures/default-page-stories.md),
it checks direct and inherited story repetition and clicks on both margins to
verify they don't yield body hits.
For the [decimal list fixture](../../../crates/rocx-layout/tests/fixtures/decimal-lists.md),
it compares the served bytes and exact labels, selects the numbered body text,
and verifies that clicks on the label ink, tab gap and left margin produce no
body hit.
For the [fixed-grid table fixture](../../../crates/rocx-layout/tests/fixtures/fixed-grid-table.md),
it compares the served bytes, checks wrapped cell ink on a table-only sheet,
and verifies that eviction and repaint retain the mixed sheet's ink and hit
overlay. A real drag still selects body text after the table; clicks on cell
ink do not yield body hits. The smoke samples pixels from the installed page
images for horizontal spans, repeated headers, vertical merges and split rows
as well. It checks split fragments for shared source identity, nonoverlapping
bands, no duplicate glyphs and no body hit on continuation ink.
For the [direct run colors fixture](../../../crates/rocx-layout/tests/fixtures/direct-run-colors.md),
it compares the served bytes, checks colored glyphs against the row-local
spans and observes the decoded image pixels. Dragging over colored text
updates scalar selection without replacing the displayed ink.
For the [direct hyperlink fixture](../../../crates/rocx-layout/tests/fixtures/direct-hyperlinks.md),
it compares the inert rectangles with scalar selection geometry and checks
the Firefox page composite for both cyan markings and dark glyphs. It clicks
and drags inside the link without replacing the page image or navigating.
For the [inline PNG fixture](../../../crates/rocx-layout/tests/fixtures/inline-png.md),
it checks the presented SVG image, exact embedded bytes, and edge pixels that
distinguish the declared stretch from aspect-preserving letterboxing. It
drags across the image-only sheet without yielding a text hit.
For the [inline JPEG fixture](../../../crates/rocx-layout/tests/fixtures/inline-jpeg.md),
it also checks the JPEG MIME, original bytes, extent and stretched edge pixels.
For the [direct underline fixture](../../../crates/rocx-layout/tests/fixtures/direct-underlines.md),
it checks the default and RGB decoration on decoded image pixels across a wrap.
For the [direct face fixture](../../../crates/rocx-layout/tests/fixtures/direct-faces.md),
it checks the pinned assets, the outlines and scales for colliding glyph IDs,
and a pointer selection in an alternate-face paragraph.

The smoke also traces calls from the real worker to the Wasm API. It checks
that stale requests do not mutate or export, edits call `apply` rather than
the package APIs, and consecutive downloads capture distinct revisions.
It logs `apply` and `exportDocx` timings separately; the tiny fixture and
browser clock granularity make these observations, not performance limits.

## Long-document viewport witness (#66)

Run the bounded Firefox diagnostic separately from the full browser smoke:

```sh
(
  set -eu
  scratch=$(mktemp -d /tmp/opencode/rocx-viewport.XXXXXXXX)
  trap 'rm -r -- "$scratch"' EXIT
  CARGO_TARGET_DIR="$scratch/target" CARGO_BUILD_JOBS=2 \
    CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0 \
    .venv/bin/python tools/serve_layout_demo.py --viewport-witness
)
```

It needs the same build, Firefox, GeckoDriver, Node and `python-docx`
prerequisites as the smoke, plus Linux `ps` for sampled process RSS. The
launcher generates a long variant of `working-text.docx` only in the staging
directory. The demo code is unchanged; a test-only preload observes real
worker replies, decode promises, and DOM mounts. The run checks 100%/200%
CSS zoom, distant jumps, paint after eviction, retained caret/input, exact
source order and cross-page clipboard text. It deliberately postpones four
old replies or decode completions during each of edit, cancel and reopen,
then checks that none installs stale ink.

The witness also opens the same short DOCX before and after the long-document
workload. It checks that none of the old opening's overlays, mounted ink or
source text remains connected after replacement. Linux `smaps_rollup` is
sampled only after settled checkpoints, not during the timing measurements.
If `Pss` is unreadable for any process, the proportional total is unavailable
rather than a sum that silently omits processes.

Add `--collect-detached` to request Firefox memory minimization after the
replacement. This opt-in check requires GeckoDriver with
`--allow-system-access`. The launcher enables it only for the disposable
loopback test driver. The report gives the remaining weak references to
old overlays, ink nodes, and source paragraphs after each round. The
mounted replacement image is a retained control. This checks collection
of those objects, not release of decoded images, graphics surfaces, or
Wasm allocations. It does not affect the earlier timing measurements.

The JSON timings are action-to-animation-callback observations of visible,
decoded DOM images, not display latency. `first` starts at the long DOCX
open, after the fixed sample has initialized Wasm. `coldJump` visits a
previously unrequested middle page, zoom checks the retained image, and
`evictedRevisit` requests and decodes the same page again in the same
session. This does not control the browser's internal decode or data-URL
caches. SVG sizes count UTF-8 payload bytes before URL encoding, not retained
decoded image bytes. Summed Firefox process-tree RSS includes the browser
environment, can double-count shared mappings, and can miss short peaks; it
does not isolate Wasm, JS, image caches, surfaces or GPU memory.
The settled proportional set size (PSS) apportions shared mappings but
is not a peak or a record of actual image-cache reclamation. DOM detachment
and PSS do not establish a heap, graphics or physical latency bound.
See the [qualification record](../../../docs/BROWSER-VIEWPORT-RECORD.md).

For a manual IME check, use a desktop input method that can commit text
supported by the fixture's pinned font and layout profile. Select text in the
editable paragraph, start composition, and check candidate position at the
rendered caret before committing. Verify one replacement in the download;
repeat with cancellation and verify an unchanged download.

## Keyboard-to-visible evidence (#64)

While the demo server and GeckoDriver are running, run this separate
headless diagnostic:

```sh
node javascript/experimental-layout/demo/keyboard-ink-proxy.mjs http://127.0.0.1:8000/
```

It inserts `X` after the working-text fixture's emoji with a trusted Firefox
WebDriver keydown and verifies the resulting trusted `beforeinput` on the
native control at the caret. Starting from the keydown timestamp, it observes
the first animation callback where the edited revision, decoded page image
source, and caret coordinates together match a settled control edit made
through **Apply edit**. The control verifies that both layers differ from the
original.
This is a **browser proxy**: the callback can run before paint, the image
source is not a displayed pixel, and headless Firefox has no physical
presentation. The JSON report labels the timing `keydownToMatchingDomMs`;
the revision accountant must report zero presentation samples.

For an actual display run, collect a continuous, lossless frame stream from
an accessible display path along with trusted edit inputs and the revisions
they applied. Keep the fixture, viewport, zoom, scale, and capture geometry
fixed within each run. Capture settled reference frames for the original
state and every applied revision, including intermediate revisions that may
be coalesced during the timed run. Derive separate fingerprints from the
ink and caret pixels (for example, separate the blue caret stroke from
neutral ink in a fixed crop of this fixture). Fingerprint each layer
independently from pixels in the **same frame**, never from the DOM revision,
decoded image, or a later screenshot. Save the raw recording, reference
frames and crop settings, clock calibration/uncertainty, input log, and any
capture drop information alongside the report. Before using results for
acceptance, check that clock uncertainty and capture cadence are sufficient
for the chosen latency limit.

The offline [capture adapter](ink-capture.mjs) takes a JSON-compatible
record with `inputs: [{ session, revision, at }]`,
`references: [{ session, revision, ink, caret }]`, and
`frames: [{ session, at, ink, caret }]`. Use an opening-specific `session`
and one calibrated monotonic millisecond clock for `at`. This adapter
assumes the trial only changes the opening through the listed applied edits.
Unknown pixels or signatures shared by more than one revision remain
unclassified; conflicting layer revisions are counted as mismatches, not
matching frames. The report separates observed exact revisions, coalesced
inputs, missing input, and unclassified/stale/mismatched frames. The adapter
does not acquire frames, digest images, validate capture provenance, or
select a latency budget. Its Node cases use synthetic signatures and
cannot substitute for a real display run.

## Geometry flow

The worker owns `ExperimentalLayoutSession` and its current physical
snapshot. On the image path it calls `session.paintPageSvg(snapshot, page)`
and sends SVG markup for an inert, separately decoded `<img>`. The visible
overlay and the image fill the same page rectangle. On the reference path
the worker transfers packed positioned glyphs and row geometry, and the main
thread positions SVG outline
instances with the row origin and baseline plus the glyph offsets. It scales
font units into 1/64 pt and flips the outlines' y axis, not the glyph
positions. The atlas is generated by glyph ID from the exact same font,
including glyphs selected only by OpenType shaping. No browser text
measurement, browser shaping, or Canvas text rendering is involved.

The image view maps viewport coordinates through its current painted
rectangle into page-local 1/64 pt; the reference view uses an inverse SVG
transform.
The worker calls `hitPosition`, which carries snapshot ownership and the
caret affinity at a soft wrap. It passes the position's scalar point to
`caretBox` and `selectionRects`. A drag across a gap keeps the last valid
selection. Layout IDs, snapshot revisions, and
pointer request IDs keep old geometry from repainting after a reflow.
During fast switching, an intermediate worker commit stays hidden unless
the newest switch fails. In that case the demo paints the worker's last
committed layout so the displayed page and its edit targets stay aligned.

For DOCX, `openWorkingPages` opens an immutable source and a draft scoped to
its first paragraph. The worker submits both visual positions to
`draft.apply`. Accepted changes only reflow the working text; they do not
preview, encode, or reopen a DOCX. The worker publishes new geometry and
collapses the selection to the returned caret. A no-op or rejection retains
the existing selection and revision; a rejection reports the source and scalar
location. Only **Download current DOCX** calls `draft.exportDocx`, against the
geometry that was visible when clicked. Cancel uses `draft.cancel` and
publishes a fresh revision with no selection.

The sectioned read-only samples use `openSizedSectionPages` and transfer each page's
dimensions from its geometry's `pageMetrics(index)`. The painter uses those
dimensions for the SVG `viewBox`, including the pointer transform.
The direct font sample instead calls `withDirectFonts` and `openDirectFontPages`
and transfers each body row's face slot from `paragraphFontSlot`. It loads the
alternate font and its own atlas only when requested. The painter reuses paths
by `(face slot, glyph ID)` and scales with that face's units per em (2048 for
DejaVu, 1000 for Noto).
The worker transfers `pageStory(index, kind)` buffers separately from the
packed body buffers. Header and footer groups use the same glyph painter
and page-local outline definitions, but don't contain body hit, caret, or
selection geometry.
`pageListLabels(index)` returns copied JS objects with label origins, baselines
and shaped glyphs. The worker posts them alongside the page buffers, without
adding them to the transfer list. Labels use the same glyph outlines as the
body and stories in a separate, nonselectable layer.
`pageTableRows(index)` (`page_table_rows` in Rust; `page_table_rows_json` in
Python) provides copied table row and cell geometry without adding body rows.
Each fragment retains the source `body_index` and `row` and reports its
half-open band range `[fragment_start, fragment_end)`. Atomic rows report
`[0, 1)`. The painter combines each placed cell row's page-local origin and
baseline with its shaped glyph offsets and sizes. The separate table layer
shares the page's outline definitions but does not participate in body navigation.
`pageGlyphColors(index)` returns body paint spans `{ row, start, end, rgb }`
(`page_glyph_colors` in Rust; `page_glyph_colors_json` in Python). The offsets
are a half-open glyph range local to the indexed row's line, not scalar
offsets. The worker posts these spans separately from the geometry buffers;
each painted glyph sets its own SVG fill without changing its shared outline.
`pageLinks(index)` (`page_links` in Rust; `page_links_json` in Python) returns
`{ paragraph, start, end, target, rect }` records. Each fragment keeps the
full link's half-open body scalar range; its rectangle uses page-local
1/64 pt. The worker sends only rectangles to the painter, which marks them
in a separate, pointer-inert layer.
The bookmark-link sample separately uses `bookmarkLinks()` (`bookmark_links`
in Rust; `bookmark_links_json` in Python) to offer one keyboard-operable
button per resolved destination. It jumps to the bookmark's starting row
and focuses the sheet, without moving the text selection, changing the URL,
or treating an ordinary click on linked text as navigation. Switching
documents clears the destination controls. External link targets stay
out of SVG and normal pointer hits. The worker reports the selected
sheet's validated body, picture and margin-story URLs only on request.
The panel discards stale replies and uses a trusted click or keyboard
activation to open HTTP(S) in a new tab with no opener or referrer.
`pageImages(index)` (`page_images` in Rust; `page_images_json` in Python)
returns `{ body_index, part_name, mime_type, x, top, width, height }` in
page-local 1/64 pt. A direct crop also reports `[left, top, right, bottom]`
in `crop`, in 1/1000 percent. The reference painter clips inside the
declared viewport; the crop creates no hit region.
An uncropped drawing can also report `flip_horizontal` or
`flip_vertical`. The painter mirrors inside the same viewport.
`imageBytes(part_name)` (`image_bytes` in Rust and
Python) looks up original embedded media; JavaScript and Python receive
copies. `imagePng(part_name)` (`image_png` in Rust and Python) still returns
bytes only for PNGs. The worker uses `imagePaint` (`image_paint` in Rust
and Python) to transfer one browser-compatible buffer per part. TIFF paint
uses `image/bmp`; other supported parts retain their MIME and bytes. The
renderer never fetches the part name or uses it as a URL.
