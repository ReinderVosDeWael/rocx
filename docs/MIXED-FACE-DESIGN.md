# First real regular/bold layout slice (#45 / #50 / #54)

Design and independent font evidence at exact #158 `044eee8596f24896052b5e58e02fefb7d6fda591`.
The proposal is for read-only cell text and stored text in an existing kind
of inline control, not general character formatting or catalog admission.
The [kernel precursor](#kernel-precursor) does not change DOCX admission.
The [locked-control increment](#locked-control-increment) uses that
precursor without relaxing the legacy openers.

## Authority and admission

- Use a separate, opt-in **weight-pair** session/profile. Slot 0 is regular;
  slot 1 is genuine bold **of the same named family**. Do not reinterpret
  `with_direct_fonts`: its alternate is a different literal family, not
  another weight. Legacy openers and their rejection boundaries stay unchanged.
- Start with the full, unmodified static DejaVu Sans 2.37 Book/Bold pair below.
  Require the caller to supply both immutable font files in order, and pin
  the exact pair by digest for this initial profile rather than treating
  names or weight flags as proof of identity. Require standalone TrueType
  faces at index zero and equal UPEM and effective ascent, descent and leading
  under `FontMetrics`. Reject before layout for a missing, invalid, swapped,
  duplicate, substituted, or unequal-scale/metric pair. No OS lookup,
  embedded-font discovery, fallback, synthesized bold or SVG outline stroke.
- Admit a single ordinary physical section and one column, with basic page
  margins and no stories or supplemental layers. Require literal
  `w:ascii` and `w:hAnsi` both `DejaVu Sans` in document run defaults; no
  other slots, hints or theme routing. Validate the selected/default
  paragraph, character and table styles so they do not change the family or
  weight. Allow inert style metadata and a uniform 12 pt effective size
  (the 12 pt session default or a guarded inherited `w:sz=24`). Admitted
  text is printable ASCII in ordinary `w:t` leaves, with the existing
  whitespace guard and only soft wrapping.
- Allow one leading `w:rPr` containing only one empty `w:b`, whose sole
  optional attribute is `w:val`: absent, `1`, `true`, `on` select bold;
  `0`, `false`, `off` select regular. No `w:b` also selects regular.
  Reject a weighted empty run instead of silently losing its authored role.
  Validate raw shape and order and compare typed readback where available;
  do not use a typed `bool` as the admission guard.
- **Cell (#50):** Allow direct weight only in ordinary runs in a guarded
  fixed-grid rectangular table: direct table-wide margins, one direct
  paragraph per cell, no active table style, content-sized whole rows
  with explicit `cantSplit=true`. Keep the table's original body slot
  without putting cell scalars in the body hit, selection, caret or
  layout-preview address space.
- **Control (#54):** Allow direct weight only on one nonempty cached run of
  a direct inline, unbound, single-line `w:text` control with `sdtLocked`,
  flanked by ordinary regular runs. Preserve tag/alias/ID and exact payload
  checks. Keep the cache in body scalar order for selection/navigation
  and its entire paragraph read-only, including the regular flanks.
  Do not bind, evaluate, update or activate the control.
- Qualify cell and control packages independently. Keep their combination
  guarded at first. Ordinary neighboring body paragraphs stay regular and
  retain the existing source-bound preview path, not a new working draft.

The [fixed-grid cell witness](../crates/rocx-layout/tests/fixtures/weight-pair-cells.md)
isolates direct bold in one cell. In Writer it changes the wrap and the
following body paragraph's placement, while the sibling cell stays put.
It supplies an independent test input, not an admission change.

## Code seams to change together

1. **Raw bridge and projection.** `crates/rocx-core/src/editor/layout_bridge/direct_faces.rs`
   (`paragraph_faces`) currently resolves one paragraph face, not a span;
   `font_sizes.rs` validates selected style ancestry and supplies active
   Latin language. Keep those legacy semantics. Give `layout_bridge.rs`
   (`paragraph`/`run_markup`) and `layout_bridge/tables.rs` (`table_cell`,
   `CheckedTable::resolve`) narrowly scoped weight policies. Add the
   single-line control branch to `layout_bridge/inline_controls.rs`; do not
   broaden `stored_fields::verify_plain_text` (shared with fields and
   drop-downs). `ResolvedStoredInline`/`collect` currently carry the source
   inline index, text and kind; carry the validated cache role with them.
   In `crates/rocx-layout/src/import.rs`, `project_body_runs` already walks
   scalar ends for sizes and checks the typed run format; `project_table`
   uses `project_runs` in cell order. Project the slots on the same scalar
   coordinates, tracking owner/order/cardinality and matching raw/typed
   text. Form canonical full-coverage spans, coalesce equal roles, and keep
   cell spans cell-local. The cached text uses paragraph size. Preserve
   control paragraph indices through `bound.rs` and its
   `ensure_editable_paragraph`; do not bypass source-anchor validation.

2. **Shape and wrap.** `crates/rocx-layout/src/text.rs::shape_with_properties`
   currently has one face and a single-UPEM `Scale`. Equal UPEM lets that
   fixed-point representation stand. Use one Rustybuzz Latin LTR buffer
   per contiguous `(slot, size)` with paragraph-global grapheme-start
   clusters, default features and no explicit language for this profile.
   Same-role XML boundaries must not suppress ligatures or kerning, even
   at a regular cache. A real face seam terminates substitution and
   kerning, not logical text. Validate span ends against grapheme
   boundaries before shaping. Preserve `shape_run`'s cluster monotonicity,
   `.notdef` error, unsafe-break flags and interpolation only between
   graphemes within a ligature. Carry cross-seam whitespace context:
   a seam isn't a preferred wrap; the existing emergency safe-cluster
   break may use it. Materialize one logical offset at the seam (two
   visual locations only at a soft wrap). Carry the slot in
   `PositionedGlyph` and materialized `Glyph`. Round the accumulated pen
   relative to the row origin, not each face run separately.
   `lib.rs::Entry` must hash, compare and charge canonical face spans
   alongside text, size and language; source segmentation isn't a key.

3. **Row metrics and bounds.** `physical.rs::{FontMetrics,BodyMetrics,RowMetrics}`
   currently chooses a face by paragraph; `compose_page` uses
   `top + ascent` for baseline and `baseline + descent` for hit-box
   bottom. The verified equal metric tuple at uniform size is correct
   for either face and an empty regular row. Keep the caret box independent
   of bold ink. `table_layout.rs::prepare_tables` uses `layout_story_band`
   for whole cells. Add a narrow face-aware cell path and check each
   glyph's real face, scale and bearings in `physical.rs::validate_story_bounds`;
   keep the existing width and band checks. Include glyph slot in line
   equality for table `matches_range`, and verify body page reuse
   invalidates changed wrapped lines. Unequal UPEMs or row metrics need a
   future common pen precision and per-row aggregation from contributing
   face-size pairs, with requalification of layout, paginator and cell
   bands; don't infer that support from this profile. `navigation.rs` and
   `selection.rs` should keep using the scalar stops and row boxes without
   needing to know the weight.

4. **Paint and hosts.** `crates/rocx-render/src/lib.rs::PagePainter::paint_page_svg`
   already namespaces `f{slot}g{id}`, scopes outline maps by immutable
   face `Arc`, and rejects foreign snapshots. It currently supplies
   `paragraph_font_slot` for body rows and slot 0 for cells. Use each
   glyph's slot instead; fill it correctly for legacy alternate paragraphs
   so existing SVG stays byte-identical. `paragraph_font_slot` should be
   `None`/`undefined` for a mixed paragraph and keep the homogeneous
   default for empty text. It is not paint authority. Expose slots in Rust,
   experimental CPython body/cell JSON (`crates/rocx-layout/python/src/lib.rs`),
   and checkout Wasm (`javascript/experimental-layout/layout.rs`,
   `page.d.ts`, `types.mts`): use a parallel `Uint8Array` for body slots
   without changing the packed glyph stride, and `font_slot` in cell JSON.
   Proposed entry points: Rust/Python `with_weight_pair` and
   `open_weight_pair_section_pages`; JS `withWeightPair` and
   `openWeightPairSectionPages`. Python does not expose the experimental
   SVG painter; qualify Python geometry and previews, and compare native
   and Wasm SVG. The demo worker transfers row-level slots, and its
   reference painter uses those or slot 0. Use the standalone browser
   renderer consumer; don't enroll mixed fixtures in the demo until the
   transport/painter can preserve per-glyph identity.

## Measured font evidence

Debian `fonts-dejavu-core` 2.37-8 supplies the full originals, not the
repository's regular subset (which renumbers glyphs). Pin these payloads
before copying into a qualification bundle; see the existing
[DejaVu license record](../crates/rocx-layout/tests/fonts/LICENSE.txt).
Neither font is added to this design commit.

| Debian file under `/usr/share/fonts/truetype/dejavu` | SHA-256 |
| --- | --- |
| `DejaVuSans.ttf` | `ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280` |
| `DejaVuSans-Bold.ttf` | `5c1247acef7f2b8522a31742c76d6adcb5569bacc0be7ceaa4dc39dd252ce895` |

HarfBuzz 10.2.0 (Debian 10.2.0-1) and fontTools 4.63.0 measured:

| Face | UPEM; hhea ascent/descent/gap | OS/2 weight/selection | `A` gid; advance; ink bounds (font units) | `fi` gid; advance |
| --- | --- | --- | --- | --- |
| Book | 2048; 1901/-483/0 | 400/`0x40` | 36; 1401; `(16,0,1384,1493)` | 5042; 1290 |
| Bold | 2048; 1901/-483/0 | 700/`0x20` | 36; 1585; `(10,0,1575,1493)` | 5038; 1518 |

`AV` shapes with first advance 1270 regular and 1446 bold, versus 1401
and 1585 for `A` alone. `See Afi now` measures 12039 design units / 4515
layout units all regular and 12451 / 4669 with only `Afi` bold at 12 pt
(64 layout units/pt). Rounding the three face runs individually would
give 4670, so the exact-fit case detects incorrect seam rounding.
This is an independent font oracle, not a Rustybuzz result or viewer-fidelity
claim. The implementation must test Rustybuzz against the pinned oracle.

```sh
uv run --offline --no-project --with fonttools==4.63.0 python -B \
  crates/rocx-layout/tests/fonts/probe-dejavu-weight-pair.py \
  /usr/share/fonts/truetype/dejavu
```

## Acceptance fixtures and falsifiers

- **Inputs:** Derive a deterministic independent `python-docx` control
  pair from `crates/rocx-layout/tests/fixtures/generate_inline_plain_text_controls.py`.
  The existing `physical-inline-locked-text-control{,-bold}.docx` differs
  only by `w:b` formatting; independent readback here confirmed `See ` and
  ` now`, the ordinary `After` paragraph, and `Afi` in raw XML (`python-docx`
  paragraph text excludes the SDT). Make new copies with the literal font
  defaults and measured widths; retain the existing guard pair. Make a
  separate regular/bold fixed-grid pair using the same run text in the
  first cell and a regular cell beside it. Use direct margins and explicit
  row keep, not the omitted-row catalog. Verify each pair has identical
  part inventory and payloads except the `w:rPr` insertion in the main part,
  and independently run Transitional schema and OPC validation.
- **Spans and stops:** Require the three true spellings and empty `w:b`
  to give the same bold geometry; explicit false and absent `w:b` give
  the same regular geometry. On the wide mixed row, `Afi` is `[4,7)` and shapes
  to slot-1 `(gid 36, cluster 4)`, `(gid 5038, cluster 5)`, with a caret
  at offset 6 inside `fi`. Assert line-relative x at `4,5,6,7` is
  `1677,2271,2556,2840`, the paragraph end is 11, and line-relative
  top/baseline/bottom is `0,713,894` for both weights. Test body hits
  at the stops, left/right navigation, and forward/reversed selection
  across both seams. Test `f|i` and `A|V` within one role (substitution or
  kerning preserved) and with a real face seam (separate glyphs or
  independent advances) without introducing a preferred wrap. In the
  kernel only, a seam `e|U+0301` must reject before shaping, independently
  of the importer's ASCII guard.
- **Fit and reuse:** Exactly 4669 layout units fit; 4668 wraps in the kernel.
  Author 1459 versus 1458 twips of usable width (4669 and 4666 after
  conversion); account for cell insets and assert measured widths. The
  regular row fits both; narrower bold wraps after the retained space
  before `now` (offset 8). Choose margins/insets in multiples of five
  twips to avoid an extra rounding variable. Assert both wrap-affinity stops and selection
  rectangles. With a one-line table plus one following body row, test
  exact page height 1788 and one-unit spill in the kernel (DOCX heights:
  559 versus 558 twips of usable height). Assert a table row stays whole,
  table-only sheets have no body caret/selection, and hits inside cell ink
  resolve no body text. Alternate regular → bold → regular in one session
  and compare with fresh cold snapshots, including a wide weight-only
  case with identical row boxes. Changed shape/wrap/page content must not
  be reused; unchanged reopen and unaffected pages should remain reusable.
- **Paint and preview:** Require `#f0g36` (regular `A` in `After`) and
  `#f1g36` on the same sheet with distinct paths and correct translations
  and scale, plus `#f1g5038` for bold `fi`. Native and Wasm SVG must match
  byte for byte; check decoded Firefox pixels in both face regions.
  Reuse the painter across a legacy alternate-font session and a
  weight-pair session to test different bytes in the same slot and
  foreign snapshot rejection. Compare Rust, installed CPython and
  Node/Wasm geometry, hits, carets, selections, diagnostics, and complete
  neighboring preview bytes. Keep `w:tbl` or `w:sdt` byte for byte and
  every non-main payload unchanged; read back the ordinary edit
  independently. Refuse insertions on both control flanks and inside the
  cache, replacements within/across the cache and fabricated table
  targets. Check that navigation refuses a snapshot-stale visual position
  (preview replacement takes plain scalar `TextPoint`s, not visual handles).
  Then retry a valid neighboring edit.
- **Negatives:** Reject opens before exposing a snapshot: malformed,
  duplicate or misplaced `w:b`; `w:bCs`, `w:i`, `w:rStyle`, inherited bold,
  active table style, unexpected family, per-run `w:rFonts`, theme,
  language/script override, non-ASCII, raw control characters, breaks
  or tabs; bound, placeholder, multiline, drop-down, rich or multi-run
  controls; weight on ordinary body or margin story runs; omitted or
  explicit splittable rows, repeated headers, spans, merges, and explicit
  minimum/exact heights. Test missing glyph via a kernel coverage hole
  (the certified full pair covers the entire admitted repertoire).
  Verify stable owner context and matching errors across the three hosts,
  not identical language exception types. Keep regression expectations
  in existing openers unchanged for both accepted and rejected fixtures.

## What this does not unblock

The untouched #50 header catalogs first hit direct cell bold in the
uniform-omitted-row checkpoint. Explicit whole rows do **not** admit
those catalogs. Guard mixed weights under both split policies until
continuation/band behavior is qualified, even with equal face metrics.
The #54 template uses `minorHAnsi` (Cambria), not the pinned DejaVu pair;
its stored bold run still rejects in the old sized opener, and its other
markup has not been qualified by this proposal. Preserve the
[formatted-cache](FORMATTED-CONTROL-CACHE-RECORD.md) and
[catalog](CATALOG-LAYOUT-AUDIT.md) diagnostics. Theme resolution, exact
Cambria Regular/Bold resources, mixed families and sizes, script routing,
fallback, bidi, inherited weight toggles, richer controls, field caches
and mutable rich-text drafts remain guarded. No Word/Writer fidelity or
issue completion follows from these independent font measurements.

## Kernel precursor

Starting from the design commit `e95b1da`, the existing shaped layout
path carries a slot with each glyph. Homogeneous calls and the internal
mixed-run witness share shape, wrap and physical page caching. Mixing
requires equal UPEM and vertical metrics; legacy homogeneous paragraphs
still select their own face metrics. Internal spans are canonicalized and
validated before entering the shape cache. No source weight resolver,
public weight-pair constructor or new DOCX opener is introduced.

The [pinned subset witness](../crates/rocx-layout/tests/fonts/README.md#dejavu-sans-bold-mixed-face-witness-45--54)
keeps the full-font advances and extents but renumbers the glyphs:
`A` collides at 34 and the bold `fi` is 326. The physical-layout tests
cover exact/one-unit wrap and spill, caret stops and wrap affinity,
kerning/ligatures on either side of a real or same-face seam, grapheme
boundary and resource guards, and warm/cold geometry. The shared painter
uses glyph slots on all layers. Its focused boundary test injects two
slots in one row, verifies separately identified real outlines and
transforms, and checks cache reuse across different face bytes and
foreign-snapshot refusal. It is not a mixed-format DOCX rendering test.

The focused native checks are `physical::tests::mixed_weight_oracle_keeps_one_pen_and_source_stops`,
`physical::tests::font_seams_split_only_different_roles_and_canonical_runs_share_cache`,
`physical::tests::face_spans_and_resources_fail_closed_before_geometry`,
and `a_row_can_paint_colliding_glyph_ids_from_two_weight_slots` in
`crates/rocx-render/tests/page_svg.rs`.

The experimental bindings transport glyph slots in the existing
geometry APIs; the Wasm record stride is unchanged. No demo fixture
uses mixed spans yet. To admit a locked control next, add explicit
family/weight resource authority and raw cache validation, keep the
containing paragraph read-only, and qualify real preview bytes, captured
geometry and decoded SVG across hosts using the proposed DOCX fixture
pair. Mixed cells and all split-row interactions are out of this increment.

Local qualification passed 267 native layout/renderer tests, strict native
and Wasm Clippy, 83 Node 26.13.1 native/Wasm comparisons (including SVG
for existing profiles), strict TypeScript, 59 demo protocol tests, and
focused installed CPython 3.15.2 geometry, diagnostic and preview parity
for the existing named-face and control profiles. The independent
HarfBuzz/fontTools subset oracle reproduced the full-font widths, and
regeneration reproduced the pinned bold and existing Noto fixture bytes.

## Locked-control increment

The separate opener admits one `sdtLocked` single-line inline text control
in one ordinary single-column section, with literal `DejaVu Sans` in both
Latin document run-default slots and 12 pt effective text. This first
profile deliberately pins the reproducible Book/Bold *subsets* rather than
the full sources proposed above: their verified outlines, advances and
metrics for the admitted printable ASCII match the full-font oracle.
It compares raw run ownership, text and format against typed inspection.
Only the cached run can select a different glyph slot. No body weight,
table, theme, script or other control admission changes.

The [independent fixture set](../crates/rocx-layout/tests/fixtures/locked-weight-controls.md)
isolates absent, false and true weight with an extra width-only variant.
The containing paragraph remains read-only even at regular flanks; the
adjacent ordinary edit agrees with the direct source-anchor transaction.
Use Rust/Python `with_weight_pair` and `open_weight_pair_section_pages`,
or JavaScript `withWeightPair` and `openWeightPairSectionPages`.
The canonical theme font resolver and its exact UTF-16 trailing-byte
guard from `f5c46eb7` are unchanged.

Local qualification on the combined tree passed 146 bridge tests, 274
layout/renderer tests, strict native and Wasm Clippy, 85 Node 26.13.1/Wasm
comparisons and strict TypeScript. Installed CPython 3.15.2 and Wasm matched
native stops, reuse, diagnostics and complete neighboring preview bytes.
Firefox 161 matched 64 native/shared SVGs and decoded all 64 sheets across
26 scenes, including the four locked-control sources. All four input
packages and the wide bold preview passed Transitional schema and OPC
validation and independent `python-docx` readback. Only the main payload
changed; restoring the edited neighbor's text restores the original body
bytes, including the full control, despite root namespace normalization.
