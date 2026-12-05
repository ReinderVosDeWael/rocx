# rocx-layout (experimental)

This checkout-only crate lays out plain paragraphs on physical pages, either
from caller-supplied page metrics or a supported single-section DOCX.
A `LayoutSession` owns the font, size and reuse state; keep it alive
across edits. A snapshot owns the geometry for one layout. A host can still
paint the previous snapshot while preparing the next one.

```rust
use rocx_layout::{LayoutSession, Affinity, TextPoint};

fn insert_at_start(font_bytes: Vec<u8>, docx: &[u8]) -> Result<Vec<u8>, String> {
    let mut session = LayoutSession::new(font_bytes, 12 * 64)?;
    let pages = session.open_pages(docx)?;
    let caret = pages.geometry()
        .caret_box(TextPoint { paragraph: 0, offset: 0 }, Affinity::Downstream)
        .ok_or("no initial caret")?;
    pages.preview_insert(caret.page, caret.x, caret.top, "Hello ")
}
```

Widths, page coordinates and font size are in 1/64 pt. In the fixed-grid
`layout` interface, `lines_per_page` is a host-supplied
capacity, not a DOCX section height. A `PlacedLine` selects a paragraph and
line from the snapshot. It carries no editable document anchor. Glyph positions
are local to the line; use the supplied font to paint them. Hits outside the
line return no result. Row numbers start at zero.

### Catalog admission audit

Pass Rocx-generated DOCX artifacts to the native audit:

```sh
cargo run --locked -p rocx-layout --example catalog_admission -- \
  crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf path/to/catalog.docx
```

The audit writes JSON with either a page count or the first layout
diagnostic for each input. In inventory mode, a rejected artifact is a
result, not a failed invocation. Add `--require-supported` before the
font path to fail the command if any artifact was rejected. This checks
admission only, not layout fidelity, cache behavior, or cross-host parity.
The [authored catalog audit](../../docs/CATALOG-LAYOUT-AUDIT.md) compares
all three bindings' catalog bytes and cold outcomes against a complete
inventory; layout qualification remains a separate gate.

## Physical pages and edits

`layout_pages(paragraphs, spec)` accepts a `PageSpec` with page dimensions,
four margins and uniform paragraph spacing. The available width determines
wrapping. Each physical row has a paragraph and line index, an x origin, and
a top, baseline and bottom. Font ascent and descent determine row height;
nonnegative font leading and inter-paragraph spacing consume space between
rows, outside the hit box. At a paragraph boundary the gap is the maximum
of font leading, the preceding after-spacing and the following before-spacing.
A row ending exactly at the bottom content edge fits.
Changing only page height or vertical margins reuses shaped and wrapped text.

`hit_test(page, x, y)` resolves a page-local point. `caret_box` maps a scalar
position back to its visual box, choosing the earlier or later line at a soft
wrap. `selection_rects` returns the visible spans in document order for a
forward or reversed selection. Empty lines and paragraph marks have no painted
width. Interior combining-sequence offsets are invalid caret stops.

`hit_position` retains the visual affinity of a click. Pass its result to
`move_caret` to move left or right by visual stop, up or down by row, or to
either edge of the row. Up/down retain a preferred page-local x even when
crossing a shorter line; a horizontal movement resets it. Positions belong
to the physical snapshot that issued them. Use `visual_position` to bind
known scalar coordinates to a new snapshot after an edit.

`plain_section` projects direct ordinary runs and explicit page dimensions
and margins, assuming a uniform caller-supplied font and size. It does not
resolve DOCX styles, themes, or effective document settings. Tables, multiple
sections, run formatting, numbering, and unsupported flow input are outside
the uniform projection. `open_pages` additionally accepts direct left, center
and right paragraph alignment, nonnegative before/after spacing, left/right
insets, and first-line or hanging indents in twips. Indents must leave positive
first-line and continuation widths and stay inside the horizontal content area.
Only the first visual line in a paragraph uses the first-line adjustment;
it does not restart at a new page or inline break.
Direct `pageBreakBefore` starts a paragraph on a fresh page without
creating a leading blank page. It does not restart on continuation rows.
Direct `keepLines` moves a paragraph to the next page only if the whole
paragraph fits there but would split on the current page. An oversized
paragraph still splits normally.
An alignment change moves rows without changing glyphs or line breaks.
`open_pages` retains the source so `preview_insert` and
`preview_replace` submit edits to the exact document that supplied the hit.
The result is new DOCX bytes; reopen those bytes in the same session to
reuse geometry. A drawable row can still be ineligible for an edit. A range
replacement or deletion must stay within one eligible paragraph.

For interactive editing, open a working draft for one eligible direct body
paragraph with one plain text run (or no runs). A draft belongs to its
layout session. Apply two visual positions from its current geometry to
insert, replace or delete in memory. A changed edit returns the new caret;
a no-op returns no caret and retains the old geometry. An error also leaves
the draft unchanged. Cancel and export take the current geometry handle;
cancel refreshes ownership, while export never changes the draft. An
unchanged draft exports the original bytes exactly.
Inspect its current body text in source paragraph order with
`source_paragraphs(geometry)` in Rust/Python or `sourceParagraphs(geometry)`
in JavaScript. This preserves empty paragraphs and authored line breaks
without adding soft wraps or page breaks. It rejects stale or foreign
geometry. This is the guarded working-draft profile, not a rich DOCX
reading-order or accessibility API.

| Operation | Rust | Python | JavaScript |
| --- | --- | --- | --- |
| Open bound DOCX | `open_pages` | `open_pages` | `openPages` |
| Physical layout | `layout_pages` | `layout_pages` | `layoutPages` |
| Hit / caret / selection | `hit_test`, `caret_box`, `selection_rects` | same spellings | `hitTest`, `caretBox`, `selectionRects` |
| Visual navigation | `hit_position`, `move_caret` | same spellings | `hitPosition`, `moveCaret` |
| Source-preserving preview | `preview_insert`, `preview_replace` | same spellings | `previewInsert`, `previewReplace` |
| Open a working draft | `open_working_pages` | `open_working_pages` | `openWorkingPages` |
| Edit or reset draft | `apply`, `cancel` | `apply`, `cancel` | `apply`, `cancel` |
| Read body text in working-draft paragraph order | `source_paragraphs` | `source_paragraphs` | `sourceParagraphs` |
| Export draft against original source | `export_docx` | `export_docx` | `exportDocx` |
| Open with resolved Latin sizes | `open_sized_pages`, `open_sized_working_pages` | same spellings | `openSizedPages`, `openSizedWorkingPages` |
| Set up two caller-supplied named faces | `LayoutSession::with_direct_fonts` | `LayoutSession.with_direct_fonts` | `ExperimentalLayoutSession.withDirectFonts` |
| Open with direct paragraph-uniform faces | `open_direct_font_pages` | `open_direct_font_pages` | `openDirectFontPages` |
| Open ordinary NextPage sections with paragraph-uniform faces | `open_direct_font_section_pages` | `open_direct_font_section_pages` | `openDirectFontSectionPages` |
| Set up the pinned 12 pt Book/Bold pair | `LayoutSession::with_weight_pair` | `LayoutSession.with_weight_pair` | `ExperimentalLayoutSession.withWeightPair` |
| Open one locked single-line text control with a regular or bold cache | `open_weight_pair_section_pages` | `open_weight_pair_section_pages` | `openWeightPairSectionPages` |
| Open a fixed-grid table with regular and bold cell text | `open_weight_pair_table_pages` | `open_weight_pair_table_pages` | `openWeightPairTablePages` |
| Display a direct bold format revision in final view | `open_weight_pair_format_revision_pages` | `open_weight_pair_format_revision_pages` | `openWeightPairFormatRevisionPages` |
| Query the paragraph's face slot | `paragraph_font_slot` | `paragraph_font_slot` | `paragraphFontSlot` |
| Open NextPage sections | `open_sized_section_pages` | same spelling | `openSizedSectionPages` |
| Inspect the physical sheet | `page_metrics` | same spelling | `pageMetrics` |
| Identify section-parity padding | `is_parity_blank` | same spelling | `isParityBlank` |
| Read header or footer paint geometry | `page_story` | `page_story_json` | `pageStory` |
| Read decimal, Roman, alphabetic, and literal bullet label paint | `page_list_labels` | `page_list_labels_json` | `pageListLabels` |
| Read fixed-grid table row paint geometry | `page_table_rows` | `page_table_rows_json` | `pageTableRows` |
| Read direct RGB glyph paint ranges | `page_glyph_colors` | `page_glyph_colors_json` | `pageGlyphColors` |
| Read inline hyperlink regions | `page_links` | `page_links_json` | `pageLinks` |
| Read atomic inline picture placement and original bytes | `page_images`, `image_bytes` | `page_images_json`, `image_bytes` | `pageImages`, `imageBytes` |
| Read browser-compatible picture MIME and paint bytes | `image_paint` | `image_paint` | `imagePaint` |
| Read only PNG bytes (compatibility) | `image_png` | `image_png` | `imagePng` |
| Read direct single underline paint | `page_underlines` | `page_underlines_json` | `pageUnderlines` |
| Read footnote and reference marker paint | `page_footnote` | `page_footnote_json` | `pageFootnoteJson` |
| Read all footnotes on a sheet | `page_footnotes` | `page_footnotes_json` | `pageFootnotesJson` |
| Read physical page border paint | `page_borders` | `page_borders_json` | `pageBorders` |
| Read the generated column separator | `page_column_separator` | `page_column_separator_json` | `pageColumnSeparator` |
| Read the logical page number and display label | `page_number_label` | `page_number_label_json` | `pageNumberLabel` |
| Read generated gutter line numbers | `page_line_numbers` | `page_line_numbers_json` | `pageLineNumbers` |

The sized section opener supports a guarded line-numbering profile for
single-column `NextPage` flow. Every section supplies a validated `start`,
`countBy`, positive `distance`, and the same explicit restart policy.
`newPage` restarts after the first sheet of each section; `newSection`
continues within a section; `continuous` carries across sections with
zero start, while a positive start resets the count. The next counted line
is `start + 1` after a reset; labels appear at multiples of `countBy`.
Directly suppressed paragraphs and structurally empty section closers do not
count. Other empty paragraphs and wrapped or hard-break text are excluded.
Labels use the session's primary face and size at the body row's baseline,
with advances right-aligned to `body_left - distance`. Unfittable labels
reject opening rather than changing body geometry or scalar hits.
Mixed numbered/unnumbered sections, custom logical page numbering, active
grids, rich body content, borders, lists, stories, and same-sheet or parity
section transitions are outside this slice. Direct paragraph page breaks
and minimum spacing remain supported. An existing sheet without ink returns
an empty collection (JSON `[]` in Python); a missing sheet returns
`None`/`undefined`. The shared Rust and Wasm SVG renderer paints the gutter ink.

The sectioned profile exposes direct single and dashed RGB page borders as
page-local stroke bands in 1/64 point, separate from text flow and hits.
Each band identifies its physical side, style, color, and whether to paint
behind authored content. An existing unpainted sheet returns an empty list
(`"[]"` in Python); an out-of-range sheet returns `None`/`undefined`. See
the [offset and display policy](../../docs/LAYOUT-PLAN.md#feature-coverage-after-the-working-text-slice).
Text-relative borders with effective header or footer stories are not supported.

The sectioned openers still reject inline vector shapes. The diagnostic for
a guarded standalone solid ellipse reports its measured intrinsic box, but
no snapshot, paint or source hit is produced.

The footnote profile accepts distinct ordinary notes with one trailing
reference per single-row left-aligned body paragraph. Notes stack in
reference order and move with their reference rows. Markers and note paint
are separate from body scalar stops; reference paragraphs are read-only.
Each note can contain up to eight nonempty unformatted direct paragraphs
with ordinary hard breaks between nonempty text rows.
Only the first paragraph carries the leading note mark. All paragraphs must
fit in one band on the reference sheet; the layout never paints a partial note.
The singular queries return the first note. The document settings may
specify a nonnegative `numStart`, `decimal`, `lowerRoman`, or `upperRoman`
`numFmt`, and `continuous` `numRestart`. The default is decimal starting at
1. Both the body marker and the note prefix use the format; `number` remains
the numeric counter. Decimal counters must fit `u32`; Roman counters must
stay in 1–3999. The smaller trailing marker must fit the remaining body row
without wrapping. A label that changes the note band height can repaginate
the body without rewrapping its text. Explicit placement, section overrides,
other restart modes, custom marks, separators, continuations, endnote flow,
and keep or widow rules remain outside this profile.

The size-aware opening is opt-in. It resolves the caller baseline, document
run size default, explicit or default paragraph style and its base chain,
and direct Latin run size. The same supplied font face is used throughout.
Each glyph carries its resolved size and each line reports the size used
for row metrics. Equivalent size runs shape together. The profile rejects
a size transition inside a grapheme and layout-affecting active style
properties it does not model, including automatic line spacing and theme
font selection. Drawing mixed sizes does not make a split-run paragraph
editable.
One-shot previews still validate native edit eligibility, not the edited
document's layout. For example, insertion at a run boundary can create a
grapheme that spans two sizes. Use a working draft when an edit must reflow
before it is accepted.

The sectioned opening accepts sections with explicit page size and margins.
In the single-column profile, later `oddPage` or `evenPage` starts insert a blank
sheet when required; it has the preceding section's dimensions and no
body, margin stories, or text positions. The profile resolves Latin sizes
under the same guarded policy. For each sheet, `page_metrics` returns
its zero-based section ordinal and page specification. Body paragraph
indices stay global across sheets; a boundary paragraph belongs to the
section it ends. Actual empty ranges and other transitions are rejected.
Sectioned openings offer the existing
one-shot insertion and replacement previews, but not working drafts.

For ordinary `NextPage` sections, an explicit positive `w:start` restarts
the logical number. With no restart numbering continues. The profile
supports explicit `decimal` and `lowerRoman` formats, with `lowerRoman`
bounded to 1–3999. A section without `w:pgNumType` uses decimal. The number label is
metadata, not a text position or painted field. Custom numbering combined
with odd/even section starts and chapter prefixes is unsupported. The label
query returns no value for synthesized parity blanks and missing sheets.

The same opening admits two equal-width left-to-right columns in ordinary
`NextPage` sections with an explicit gap. Text rolls from
left to right and then to a new physical sheet. The gutter and empty
column bands have no text hit. The initial profile rejects mixed
pagination rules, rich paint, tables, stories, continuous transitions,
and any column width that cannot be represented exactly in layout units.
Column layout does not rebalance the final sheet.
An optional separator in an exactly centered, sufficiently wide gutter
adds no hit or source offsets. With zero paragraph spacing it runs from
the body top to the body bottom on continuing sheets and to the deepest
laid-out row on the final sheet. Rule coordinates use 1/64 pt.

The separate direct-font sectioned opening requires the two-face catalog. It
uses the same document-default, paragraph-style and direct-run face cascade as
the single-section direct-font opening. It supports ordinary body text and
line breaks across single-column `NextPage` sections, including an empty
section-boundary paragraph. Query each sheet's metrics and use the face
slot carried by each glyph for painting: Rust `Glyph::font_slot`, Python
`font_slot` in geometry JSON, Wasm `glyphSlots` in packed pages and
`font_slot` in cell JSON. The paragraph slot is a homogeneous-paragraph
query, not an outline key. Unknown effective
faces and missing glyphs are errors, not substitutions. Tables, lists, rich
inlines, and odd/even section starts are not admitted by this profile.
One-shot previews do not validate the edited document's layout until
reopened.

`open_direct_font_section_pages` (Rust/Python) / `openDirectFontSectionPages`
(JavaScript) treats direct `w:jc="start"` as physical left only when the same
paragraph explicitly disables `w:bidi`. Missing, active or malformed direction
does not establish left-to-right flow. Logical `end` remains unsupported.

The sized and named-face sectioned openings resolve guarded inherited spacing
for ordinary body text and line breaks. Nonnegative `before` and `after`
twips cascade independently through document defaults, the selected paragraph
style's `basedOn` chain, and direct overrides. The inherited line pair must
explicitly specify `auto` and a multiplier of at least 240; a complete
direct `auto` or positive `atLeast` pair can replace it. The multiplier
uses the selected paragraph face's natural advance, including for empty
rows, and does not enlarge the ink or hit box. Automatic before/after gaps,
contextual spacing, partial or exact line pairs, rich body formatting, and
combining inherited spacing with inline page breaks remain unsupported.
Margin stories remain separate: active inherited spacing there rejects even
in a dormant variant, rather than being ignored or applied using body geometry.

Only the sectioned face opening accepts literal `w:eastAsia` and `w:cs`
font names alongside the equal `w:ascii`/`w:hAnsi` pair in document defaults
or selected paragraph-style ancestry. Affected paragraphs must contain only
printable ASCII text and ordinary line breaks, so the other font slots are
not used or looked up. Mixing literal and theme slots, font hints, direct
non-Latin slot declarations, and script routing remain unsupported. The
[Writer-derived probe](tests/fixtures/application-corpus/writer-provenance.md#inherited-font-probe-45)
isolates this case; it is not an admission result for the untouched export.

The same sectioned named-face opening can retain inherited `w:szCs` from
document defaults or selected paragraph-style ancestry when every affected
body or referenced story paragraph stays within that printable-ASCII guard.
Only the Latin size (`w:sz`) contributes to geometry and ink. This also
checks dormant story variants. Direct `w:szCs`, complex-script text and
forced-script formatting remain unsupported.

`open_direct_font_section_pages` (Rust and Python) /
`openDirectFontSectionPages` (JavaScript) also accepts the exact inherited
`w:lang` tuple `w:val="en-US" w:eastAsia="en-US" w:bidi="ar-SA"` from
document defaults or selected paragraph-style ancestry under that same
script guard. The body and primary-face story shaper use explicit English,
so a face's OpenType localization can change glyphs, widths and wrapping.
There is no proofing or dictionary hyphenation; unsuppressed automatic
hyphenation, other language declarations and direct `w:lang` reject.
Source-bound previews preserve inherited declarations; reopening the
edited document checks eligibility again.

Under the same printable-ASCII guard, the named sectioned opening also
accepts just the inherited tuple `asciiTheme=minorHAnsi`,
`hAnsiTheme=minorHAnsi`, `eastAsiaTheme=minorEastAsia`,
`cstheme=minorBidi`. It reads the literal minor Latin typeface from the
main part's unique internal theme relationship. The exact, case-sensitive
family must match both a slot name and the index-zero font's Unicode family
metadata in the caller's bytes (static regular face). Body paragraphs can
use either slot; referenced margin stories, even dormant ones, still
require the primary slot. No font is loaded from the host or substituted.
Direct theme fonts, mixed literal/theme cascades, theme overrides,
embedded font declarations, and general theme and script routing remain
unsupported.

Text headers and footers are separate paint layers for sectioned openings.
Paragraphs wrap at the effective section's content width, and each line
aligns within those same margins.
Direct left, center and right paragraph alignment is supported; without an
explicit alignment, text starts at the left margin. Inherited paragraph
alignment and justification are not supported. Story text must fit between
the explicit header/footer distance and the body margin, and its glyph ink
must stay within the band. Stories cannot reflow the body or be targeted by
body hits or body editing.
Direct six-digit RGB on story runs produces a story-local glyph paint layer:
`page_story(...).glyph_colors` in Rust, `glyph_colors` in Python's
`page_story_json(...)`, and `pageStory(...).glyphColors` in JavaScript.
Uncolored runs use black; automatic, theme and style-derived colors and
color boundaries that cut a shaped cluster are rejected. A linked story
retains the direct colors of its physical part. SVG and the demo's reference
painter apply these overrides separately from body ink.
Active first-page and even-page variants are
selected by title-page precedence and physical sheet number; a missing
effective variant stays blank. The sized sectioned opener reads clean
simple `AUTHOR`, `TITLE`, and `SUBJECT` results as saved text, without
evaluating or updating the fields. Simple `PAGE` and `NUMPAGES` require
an explicitly locked cache and display its saved text, not physical page
numbers. Other fields, objects and unsupported
story formatting are rejected. The profile limits story work
to 256 effective slots and 32 physical parts, with at most 64 blocks,
512 runs and 16 KiB of text per part.

The named-face sectioned opener uses those same header/footer slots, bands
and paint. Each story paragraph, including an empty one, must resolve to
the primary face (slot zero). Story glyphs never take the font slot of a
body paragraph with the same index. The named opener checks story markup
and face declarations even when `titlePg` or `evenAndOddHeaders` disables
that slot; only enabled slots are laid out. Reusing an internal relationship
for different slots is allowed; two references for the same kind and
variant in one section are not.

The direct-font opening is opt-in for the sized, single-section Latin
profile. Supply two names and their font bytes up front. A paragraph uses
one effective face. Equal `ascii` and `hAnsi` declarations resolve from
document defaults, the selected paragraph style's base-to-leaf chain,
and direct runs, in that order. Without a declaration, text uses slot zero.
Empty paragraphs use their inherited face metrics. The opening rejects
mixed, unknown, theme and non-Latin face selections rather than substituting
a system font. An outline atlas must use both the face slot and glyph ID; scale
with that face's units per em. Font declarations remain in the DOCX after
eligible source-bound preview edits. This opening does not support working
drafts, margin stories, or tables.

In the sized and named-face sectioned openings, a final standalone inline
page-break run after ordinary text can move the next ordinary paragraph to a
fresh sheet.
The break has no glyph or scalar stop; the source paragraph remains
selectable but read-only. The next paragraph keeps its original body index
and can still be edited.

The sized sectioned opener accepts direct single-level decimal, Roman, or Latin
alphabetic lists with an explicit positive start and `%1.`, and direct
decimal lists with up to nine contiguous levels and cumulative templates
(`%1.`, `%1.%2.`, …, `%1.%2.%3.%4.%5.%6.%7.%8.%9.`). `upperLetter` and `lowerLetter` follow
Word's repeated-letter order (`Z.`, `AA.`, `BB.`), with a layout limit
of 32 letters (counter 832). A nested item requires all ancestors of its
current branch to have appeared in its own numbering instance. Advancing
a level clears its descendants, which restart from their configured starts.
Instances advance independently in body order. Each
left-aligned label must fit before the explicit numbering tab at its text
indent. A direct single-level `bullet` accepts only the literal `•` (U+2022)
in the pinned face, with an explicit positive start (unused for bullets),
left alignment, and a tab suffix. The bullet may use an authored `left`
tab instead of `num` at the same text indent. Picture bullets, font-dependent
symbols, style-linked lists, replacement levels, explicit restarts, other suffixes,
and conflicting paragraph indents are outside this profile. Generated
labels are paint-only, do not hit a text caret, and do not change the
source paragraph's scalar offsets.
Single-level decimal instances can override the level-0 start with one
positive `w:startOverride`. It does not change shared abstract numbering
or the start of any other instance. Other start overrides stay guarded.

Sectioned openings accept inline fixed-grid tables with matching explicit
table, grid and cell widths and table-wide cell margins. Four direct
`w:tblCellMar` sides in twips take precedence. If the direct element is
absent, rows may use all four explicitly authored twip margins on the
relationship-selected default `TableNormal` style, except for rows with
explicit `cantSplit=false`. Named table styles, settings overrides, base
or conditional table styles, and partial margin sets are not resolved.
The effective margins must leave text width in each grid column.
A cell contains one plain size-aware paragraph. An atomic row advances
body flow by the height of its tallest cell including margins, and starts
a fresh sheet if it cannot fit in the remaining space. A direct
`cantSplit=false` row can instead split at complete cell-line bands.
A row with no `w:trPr` also permits splitting when there is no style row
rule. It is supported only with zero top/bottom cell margins, one size
for all cell defaults and runs, and individually measured, contiguous
line boxes that agree at every shared band index. Cells may finish on
different bands; no cell's line box is stretched. If `w:trPr` exists,
direct `w:cantSplit` is still required in this profile.
Fragments have the same source `row` and expose a half-open
`fragment_start`/`fragment_end` band range. Atomic rows report `[0, 1)`.
Split tables cannot contain repeating headers, vertical merges, or an
explicit minimum or exact row height. Unsupported table styles, auto-fit,
nested tables, and indivisible geometry too tall for a fresh sheet are rejected.
Direct horizontal spans are accepted when the row covers
its grid exactly and each cell declares the width of the columns it covers.
An explicitly marked leading header group stays with the first data row
and paints again on continuation sheets. Each copy has the original
source row index and `repeated_header: true`; header-plus-data rows that
cannot fit on a fresh sheet are rejected.
Direct vertical merges keep connected row groups on one sheet. A restart
reports its `row_span`; an empty continuation reports zero and adds no
glyphs. An unfit row group or a merge that crosses a repeating header
boundary is rejected.
An explicit positive `atLeast` row height acts as a minimum, including
for repeated or vertically merged rows. A direct positive `exact` height
sets the full row extent without moving the top-aligned cell text. The
opening rejects a height that does not contain all wrapped cell line boxes,
glyph ink, and top and bottom margins, or that exceeds a fresh page body.
Exact heights cannot be combined with splittable rows, repeated headers,
or vertical merges in the same table. Automatic and implicit height rules
on `trHeight` remain unsupported (omit `trHeight` for content-sized rows).
Direct table alignment (`w:jc` left, center, or right) places a rectangular
fixed grid within the section's body width. For center, an odd spare layout
unit goes on the right. It moves the row, cell, and cell text origins, not
cell wrapping, pagination, or carets. Directional or inherited alignment,
table indentation or floating positioning, and explicit alignment combined
with spans, repeated headers, split rows, or explicit heights are unsupported.
The sectioned entry points are Rust `open_sized_section_pages`, Python
`open_sized_section_pages`, and JavaScript `openSizedSectionPages`;
the row bounds are returned by Rust `page_table_rows`, Python
`page_table_rows_json`, and JavaScript `pageTableRows`.
Table paint is separate from body caret hits and editing.
An existing page with no table rows returns an empty collection from the
table query; missing pages return no result.

Guarded sectioned body runs may use explicit sRGB color. Color overrides
address half-open glyph ranges on a physical body row and are not part of
shaping, wrapping, pagination, or caret geometry. Theme and automatic
colors and color changes inside one shaped cluster are rejected.

Direct sectioned body hyperlinks can display eligible text using an
external HTTP(S) relationship in the document package. The engine
does not follow or fetch links. An ordinary standalone line break can
separate two nonempty text segments in a direct external link. A
standalone tab can instead use one explicit left stop in an otherwise
ordinary paragraph. Read the line-local regions with Rust
`page_links()`, Python `page_links_json()`,
or JavaScript `pageLinks()`; each retains the entire link's scalar range.
A linked paragraph is selectable but read-only in this profile;
ordinary paragraphs use the existing edit previews.
For a link containing only a guarded standalone inline picture, the
existing Rust `page_images()`, Python `page_images_json()`, and JavaScript
`pageImages()` records expose `link_target`. The target is metadata, not
a body caret, text region, navigation action, or rendered URL.
Plain external text links in default, first and even headers and footers report a `links` array in
Rust `page_story()`, Python `page_story_json()`, and JavaScript
`pageStory()`. Regions use story-local paragraph and row indices and
page-local coordinates, not body link coordinates. The selected part
owns the saved target; layout never fetches or activates it.

The sectioned profile exposes bookmarks whose paired markers are direct
children of consecutive ordinary body text paragraphs in one section. Read them with
`geometry.bookmarks()` in Rust, `geometry.bookmarks_json()` in Python, or
`geometry.bookmarks()` in JavaScript. Each record gives `name`, `paragraph`
(the original start body slot), `start` (inclusive), and `end` (exclusive) in
Unicode scalars. `end_paragraph` appears only for a different end body slot.
Equal endpoints in one paragraph represent a point bookmark, which has a
caret position but no selection rectangle. Use the usual caret and selection
APIs to locate the range on one or more sheets. The markers add no paint,
glyphs, or offsets. All covered paragraphs are read-only, while previews
in other paragraphs retain the pair. Overlaps and nesting are reported
in start-marker order. Cross-section, column-scoped and ambiguous
bookmarks remain unsupported.

Guarded single- and cross-paragraph comment anchors are available through
`geometry.comment_ranges()` in Rust, `geometry.comment_ranges_json()` in
Python, and `geometry.commentRanges()` in JavaScript. Each half-open scalar
range gives its start paragraph and, when different, `end_paragraph`,
along with the comment ID, owner part and saved author metadata.
The separate story is a list of paragraphs of `{text, bold}`
runs, with ordinary line breaks in `text`. Crossing ranges are returned
in start-marker order. This is read-only metadata: it does not paint
balloons, change body hits, or provide an edit target inside the story.
All covered body paragraphs are read-only. Ranges may span ordinary
body paragraphs on different sheets, but not tables or section boundaries.

Direct body text links with only `w:anchor` can target an exact name from
those guarded body bookmarks. Use `geometry.bookmark_links()` in Rust,
`geometry.bookmark_links_json()` in Python, or `geometry.bookmarkLinks()` in
JavaScript. Each record has the source `paragraph`, `start`, and `end` in
body Unicode scalars and a `target` with the destination bookmark's name
and full range. Links are returned in source order. They are not URLs,
do not appear in external page-link regions, and add no link paint or
navigation. Both source and destination paragraphs are selectable but
read-only in layout previews. Unresolved and mixed relationship/anchor
links, additional internal link attributes, and links in other stories
are outside the profile. Bookmark destinations still require ordinary
direct text runs, so a source link cannot share its destination paragraph.

A body paragraph containing exactly one plain embedded inline PNG, JPEG, GIF, BMP, or TIFF can
occupy its own extent in the sectioned flow. Image-only sheets have no
text-position rows. The placement reports page-local coordinates, an internal
part name and canonical package `mime_type`. Changing the pixels or
format without changing the declared extent reuses placement.
JPEG admission requires a decodable sequential grayscale or RGB stream,
matching `image/jpeg` content type, and no bytes after the end marker.
GIF admission requires matching `image/gif` content type and a decodable
single opaque, non-interlaced frame covering the canvas, with a global
palette, default pixel aspect ratio, no extensions, and no bytes after
the trailer. Animated and other GIF variants are unsupported.
BMP admission requires `image/bmp`, a 40-byte Windows bitmap information
header, and complete padded, bottom-up 24-bit uncompressed rows. Palettes,
compression and alternate headers stay guarded.
TIFF admission requires `image/tiff` and a classic little-endian directory
describing one top-left, contiguous, uncompressed 8-bit RGB strip with
the baseline tags. `image_bytes` (Rust/Python) and `imageBytes` (JavaScript)
return the original media. `image_paint` (Rust/Python) and `imagePaint`
(JavaScript) return a MIME/payload pair: TIFF uses a padded bottom-up
BMP derivative, and the browser-native formats use their original media.
Distinct TIFF derivatives are limited to 8 MiB per opening.
Pixel dimensions are limited to 1–4096 on each edge. Encoded media is
limited to 8 MiB per part and 16 MiB total. Within each opening, distinct
JPEG parts and distinct GIF parts have separate 32 Mi-pixel validation
budgets. Direct nonnegative integer source insets in `a:srcRect` may
crop a standalone picture as long as the visible source rectangle is
nonempty. The crop is paint-only and still fills the original extent.
Direct horizontal and vertical flip switches may mirror an uncropped
standalone picture inside its original extent. The optional
`flip_horizontal` and `flip_vertical` properties retain explicit false
values. `rotation_degrees` retains explicit zero or a direct clockwise
90°, 180°, or 270° turn on a square picture without active crop or flip.
Rotation does not change its declared extent or body hit behavior.
External, floating, non-square rotated, arbitrarily rotated,
cropped-and-flipped, or mixed text/image content remains outside this profile.

A standalone locked-canvas ellipse with solid sRGB fill and matching
declared, group and shape extents uses the same atomic placement. It has
no outline or text and is not an image part. Read page-local bounds and
fill with `page_ellipses` (Rust), `page_ellipses_json` (Python), or
`pageEllipses` (JavaScript). Ellipses have no body caret or edit positions;
recoloring an ellipse with unchanged extent preserves body placement.

The sized section opener reports guarded standalone stacked fractions
through `page_fractions` (Rust), `page_fractions_json` (Python), or
`pageFractions` (JavaScript). A caller-supplied static TrueType MATH
face shapes the two numerical operands. The box, operand glyphs, and
rule are read-only paint geometry in 1/64 pt; there are no body hits or
caret stops inside the box. Linear, mixed, and styled math stay guarded.

The same opener reports a guarded workbook-free column chart through
`page_charts` (Rust), `page_charts_json` (Python), or `pageCharts`
(JavaScript). The chart reserves its declared extent without creating
body hits. Plot bounds, the zero line, bars and label positions use
box-relative coordinates in 1/64 pt. Labels use the supplied static
TrueType face; values are signed hundredths. Zero values retain a label
but no bar. Custom chart styling, mixed drawings and external data stay
outside this profile.

`page_labeled_shapes` (Rust), `page_labeled_shapes_json` (Python), and
`pageLabeledShapes` (JavaScript) report supported inline locked-canvas
rectangles and ellipses. Each reserves the declared extent and paints
a centered, single-line label using the pinned face. Label coordinates
are box-relative in 1/64 pt. The box has no body text offsets or hits.

`page_text_boxes` (Rust), `page_text_boxes_json` (Python), and
`pageTextBoxes` (JavaScript) report standalone DrawingML text
boxes and their separately sized and colored lines. Positions use
1/64 pt with box-relative label coordinates. The text is read-only
and not part of body source offsets. A supported page-relative,
foreground `wrapNone` box has `floating: true` and follows its
read-only anchor paragraph without reserving body space.

Direct single underlines on eligible sectioned body runs use the pinned
font and run size. Each visible line fragment reports a separate paint
rectangle with a half-open source scalar range. An absent RGB override
uses the same default color as ordinary glyphs. Underline-only edits
reuse geometry; other underline styles and inherited underlines are
outside the profile.

Sectioned body paragraphs can use direct left, center, and right tab
stops without leaders, in undecorated, unindented, unnumbered,
left-aligned paragraphs. Up to 32 increasing positive stops must fit
inside the text width. Each tab is one selectable source scalar with
no glyph. The next explicit stop strictly ahead of the pen anchors
the start, midpoint, or end of the following field's shaped advance
through the next tab or hard row end, including spaces. An empty
field ends at its stop. A center or right stop that cannot leave a
positive selectable gap is rejected rather than skipped. Tabbed rows
that need soft wrapping or fallback stops are rejected. Bar, clear,
start/end, inherited stops and leaders remain unsupported.

With no paragraph stops, ordinary left-aligned text/tab runs can use a
positive integer `w:defaultTabStop` from the related settings part.
Use `open_sized_section_pages` (Rust/Python) or `openSizedSectionPages`
(JavaScript). Select the next multiple strictly ahead of the pen without
rounding each increment, and reject rows that would wrap. No implicit
setting or fallback after explicit stops is used.

A direct decimal stop is supported when it is the only declared stop and
the relationship-selected settings explicitly set `w:decimalSymbol` to
`.`. Each tabbed hard row must have one tab followed by a field containing
only ASCII digits, a period, and ASCII digits. The caret before the period
lands on the stop; the period must have its own shaping cluster. The same
positive-gap and no-wrap rules apply. Other separators, signs, grouping,
missing fractions, mixed or repeated stops, and rich inlines in the
paragraph are rejected rather than approximated. Tabs and hard breaks must
be explicit run elements, not control characters inside `w:t`.

Tabbed paragraphs are selectable, not preview-editable.
The sized sectioned opener is `open_sized_section_pages` (Rust and
Python) or `openSizedSectionPages` (JavaScript).

This opener treats direct `w:jc` with `w:val="start"` as physical
left alignment only when the same body paragraph explicitly disables
`w:bidi`. This also applies to eligible standalone trailing page-break pairs.
Active bidirectional text and inherited logical alignment remain unsupported.

Direct `w:jc` with `w:val="both"` is available in this same opener for
ordinary Latin body text with supported sizes and line breaks. Interior
U+0020 spaces expand on soft-wrapped rows without changing row breaks,
pagination, or scalar offsets. Hard-ended and final rows keep their natural
widths. Inherited justification, margin stories, cells, two-column flow,
lists, gutter line numbering, tabs, and rich inlines are outside this
justification slice.

The same sized sectioned opener displays unformatted stored result text
for clean direct simple or complex `DATE`, `TIME`, `AUTHOR`, `TITLE`, and
`SUBJECT`, plus bare simple or complex `PAGE`, `NUMPAGES`, and
`REF Name` with an explicit lock. A locked body REF displays the saved text
even when its named bookmark is missing.
A complex field must fit in one body paragraph and use standalone begin,
instruction, separator, and end runs, with a nonempty text cache.
Saved body text in either encoding can use direct RGB and one
nested same-encoding level when both fields explicitly lock their clean
saved results. Mixed or deeper nesting, story nesting, other rich
formatting, dirty or malformed results, switches and extra arguments,
and unlocked page or REF caches remain outside this profile.
The layout engine never evaluates the instruction or reads metadata to
replace the cache, even after repagination. Only the stored text contributes
to scalar offsets; the field paragraph is selectable but read-only in previews.

For eligible direct text-only tracked revisions the sectioned openers
show the final text: inserted text is visible, deleted text is not.
Offsets count displayed scalars and the entire revision paragraph is
read-only in layout previews. Opening does not accept or reject
revisions in the package.

Unbound direct inline plain-text and drop-down controls display only their
stored text in `open_sized_section_pages` (Rust and Python) /
`openSizedSectionPages` (JavaScript/Wasm). With explicit `w:multiLine`,
one unformatted text run can include ordinary `w:br` line breaks. Each
break counts as one scalar, just as in ordinary body text. A drop-down
requires explicit single-line labels, unique
nonempty choice values, and a stored selection (`w:lastValue`) whose label
matches the single unformatted cached text run exactly. Layout does not
select an item or repair stale text. Stored locks are preserved, and even
an unlocked control's entire paragraph is selectable but read-only in
layout previews. Block, rich, bound, nested, and placeholder controls
are not supported. Multiline controls with formatted or multiple runs,
tabs, or page/column breaks are also rejected.

The formatted physical openings also honor direct `keepNext`. A chain
that fits on a fresh sheet moves together when it does not fit where it
starts. An oversized chain can split; explicit page breaks and section
boundaries end a chain. This applies to working-text reflow as well as
one-shot openings.

Explicit direct `widowControl` avoids a one-row page fragment when a
two-row split is possible. It preserves wrapping and existing carets and
falls back to ordinary splitting if the available height cannot satisfy
the rule. Inherited and implicit widow control are not resolved.

An explicit positive `atLeast` paragraph line spacing reserves a
minimum row height for pagination without enlarging caret or hit boxes.
The single-section sized profile also accepts explicit direct `auto` spacing
with an integer `w:line` of at least 240 (1×). Use Rust and Python
`open_sized_pages` / `open_sized_working_pages` or JavaScript `openSizedPages`
/ `openSizedWorkingPages`. The pinned font's natural line advance, including
leading, is multiplied by `w:line / 240` and rounded to the nearest layout unit.
Extra height is reserved below the original caret box. Explicit 1× is
geometry-equivalent to no line-height request. This direct-only form does not
resolve implicit rules, exact spacing, or multipliers below 1×, and is not
enabled in the plain, named-face, or sectioned openings. The sectioned
inherited-spacing cascade above is a separate profile.

The initial profile shapes Latin text, supported combining accents and selected
punctuation and emoji with face 0 of the supplied font. Unsupported characters
and missing glyphs are errors with paragraph and scalar locations. LF starts
a new line; empty lines have a caret. Spaces keep their advances. An overlong
word splits only at safe shaping boundaries, so an indivisible span may be
wider than the requested line. Glyph `y` increases downwards from the baseline.

Identical paragraphs share geometry even at different document positions.
The session retains up to four recently used width pairs per cached paragraph
(first visual line, continuation lines), subject to its byte budget. Changing
width can still hit the shaping cache. `LayoutSnapshot.reuse` counts hits for this
call, including duplicates within the call. The default paragraph budget
is approximately 16 MiB with at most 8,192 entries. Page checkpoints, font
bytes, the live input and snapshots are separate from that budget. Page
validation scans the document; a page hit reuses its placements.

Draft `apply` and `cancel` reuse unchanged wraps from the active snapshot in
Rust, Python and Wasm, even with a zero paragraph-cache budget. Those wraps
count as line hits, not shaping-cache hits. The edited paragraph still goes
through the normal cache and pagination still validates its checkpoints.

| Cache operation | Rust | Python | JavaScript |
| --- | --- | --- | --- |
| Supply budget in bytes | `LayoutSession::with_cache_budget` | `LayoutSession(..., cache_budget=n)` | `ExperimentalLayoutSession.withCacheBudget` |
| Inspect occupancy | `session.cache_stats()` | `session.cache_stats` | `session.cacheStats` |
| Drop cached work | `session.clear_caches()` | `session.clear_caches()` | `session.clearCaches()` |

Clearing releases session-owned shapes, wraps and page checkpoints. Live
snapshots remain drawable, hittable and usable for draft reflow. Cache
byte counts are estimated charges, not process memory measurements; native
and Wasm allocation sizes can differ.

With the Python layout consumer and `python-docx` installed, run
`python tools/benchmark_layout.py` from the repository root. It reports
opening, edit reflow, and export separately and compares every page of the
warm draft to a fresh layout of the exported document.

## Pinned locked-control profile

In Rust and Python use `with_weight_pair(book, bold)` and
`open_weight_pair_section_pages(docx)`; in JavaScript use
`withWeightPair(book, bold)` and `openWeightPairSectionPages(docx)`.
Supply the exact [DejaVu Sans Book and Bold subsets](tests/fonts/README.md)
in that order. The constructor verifies their digests and equal vertical
metrics and scale. The session uses 12 pt; there is no host font lookup,
substitution, or synthesized bold.

The opt-in opener requires a basic single-column section with explicit
page geometry and effective 12 pt DejaVu Sans. Document defaults must
either name `DejaVu Sans` in both Latin slots or use the guarded minor
theme tuple whose relationship resolves to exactly `DejaVu Sans`.
It displays one direct, unbound
`sdtLocked` inline plain-text control after an ordinary regular run.
Each run contains one nonempty printable-ASCII text leaf; only the cache
may contain direct `w:b`, whose on/off value selects bold or regular.
Only soft wrapping is supported. Tables, stories, fields, lists, bindings,
placeholders, other control types, other font routing, and bold ordinary
body runs stay guarded. A theme that names Cambria or another family
does not fall back to the pinned pair.
Inherited nonnegative paragraph gaps and explicit automatic line spacing
at or above one line use the existing physical spacing rules. Direct
paragraph formatting and inherited exact line height remain guarded.
The validated English language triple participates in Latin shaping;
the stored complex-script size has no effect on admitted ASCII text.

The cache participates in body hits and selection, but the entire
containing paragraph remains read-only. Separate paragraphs with direct
unformatted text insertions or deletions are also read-only: inserted
text appears in final view, and deleted text does not. A separately
validated pair within one paragraph paints only its move destination.
The profile rejects mixed revision/control paragraphs and unpaired moves.
A neighboring ordinary paragraph still supports a source-bound preview. No activation, evaluation,
control editing, or working draft is supported. The
[independent fixtures](tests/fixtures/locked-weight-controls.md)
exercise the three experimental hosts, not the published authoring API.

## Pinned regular/bold table profile

Use the same pinned pair through `with_weight_pair` (Rust/Python) or
`withWeightPair` (JavaScript). Call `open_weight_pair_table_pages` in Rust
or Python, or `openWeightPairTablePages` in JavaScript. The locked-control
opener and the sized sectioned opener keep their existing restrictions.

This profile requires one table in single-column `NextPage` flow. The table
has a fixed rectangular grid, direct table-wide cell margins or insets from
an inert `TableNormal`, and default alignment. Content-sized rows either
stay together with `cantSplit` or use guarded uniform line bands when row
properties are omitted. Each cell has one
ordinary paragraph with printable ASCII runs; only cells can select direct
regular or bold with `w:b`. The effective font is 12 pt DejaVu Sans without
explicit shaping language. Reject merges, explicit row heights, explicit
split requests, header rows, active table styles, rich cell inlines and controls.
Supported header and footer variants compose separately using the Book face;
they remain read-only and do not create body hits.
Ordinary headers may inherit guarded paragraph gaps and automatic line
spacing when the final reservation fits the top margin band. Inherited
footer spacing and rich story content remain guarded.

Cell geometry exposes face slots per glyph, but cell scalars never become
body caret, selection or edit positions. Adjacent body paragraphs still
support source-bound previews. See the [regular/off/bold cell fixtures](tests/fixtures/weight-pair-cells.md).

## Run the consumers

- **Interactive browser demo:** from the checkout run
  `just layout-demo`, then open `http://127.0.0.1:8000/`. It uses Node, not Python.
  Install the `wasm32-unknown-unknown` Rust target and `wasm-bindgen-cli`
  0.2.130 first. See the [demo guide](../../javascript/experimental-layout/demo/README.md).
- **JavaScript:** see the [experimental Wasm consumer](../../javascript/experimental-layout/README.md)
  for build and parity-test commands. `ExperimentalLayoutSession.layout(...)`
  returns a snapshot with `page(index)`, `hitRow`, `reuse` and `revision`.
  Page buffers are transferable and can outlive the Wasm snapshot.
- **Rust:** `cargo test -p rocx-layout`. `cargo run -p rocx-layout --example
  pages -- FONT.ttf` writes complete page geometry for the two-paragraph
  parity sample. The edit-loop integration test uses a `python-docx` fixture,
  submits a hit as a `rocx` insertion and compares warm and cold reflow.
  To measure first layout, a one-character edit near the start and one near the
  end of 1,000 distinct paragraphs, run `cargo run --release -p rocx-layout
  --example reflow -- FONT.ttf`. It also checks both edits against cold results.
  Append `--physical` for physical page reflow; use `--example docx_reflow
   -- FONT.ttf INPUT.docx` to time opening, source-preserving preview, and
   reopening separately on an actual DOCX. Append `--working PARAGRAPH`
   (zero-based) to time in-memory reflow and explicit draft export separately.
  The [separate renderer example](../rocx-render/README.md) draws a physical
  page from these positioned font outlines.
- **Python:** locally install this directory in a CPython 3.15 environment
  with `pip install ./crates/rocx-layout`, then run
  `python crates/rocx-layout/tests/python_consumer.py`. The checkout-only
  `rocx_layout.LayoutSession(font_bytes, size).layout(paragraphs, width, rows)`
  returns a snapshot with `page_count`, `page_json(index)`, `hit_row` and
  `reuse`. Run the consumer with `--native` and `python-docx` installed to
  compare geometry and edited package bytes to fresh Rust results.

See the [layout plan](../../docs/LAYOUT-PLAN.md) for qualification and later
input profiles.
