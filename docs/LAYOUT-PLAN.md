# rocx-layout: from a DOCX paragraph to an editable page

**Experimental · First slice landed in [PR #97](https://github.com/ReinderVosDeWael/rocx/pull/97).**
`crates/rocx-layout` is a headless Rust workspace member. The native examples
and [browser worker demo](../javascript/experimental-layout/demo/README.md)
draw positioned outlines. The same physical row geometry drives the pointer,
caret, and selection queries.

The [kernel](../crates/rocx-layout/README.md) supports a fixed row grid and
physical pages. Physical layout uses a single section's explicit dimensions
and margins, one supplied font and size, and left-to-right text. Both paths
share shaping and wrapping caches. Geometry for physical pages also includes
baselines, half-open row boxes, source caret lookup with wrap affinity and
selection rectangles and visual caret navigation. Bound import handles
direct paragraph alignment, overlapping before/after spacing and horizontal
indents. First-line and continuation widths have separate cache keys from
the paragraph's page placement. The bound DOCX path retains the exact source behind
the displayed snapshot for insertion, replacement and deletion previews.

The prototype uses rustybuzz for glyph selection, advances and safe-break
flags, with unicode-segmentation for caret boundaries. It keeps design-unit
positions until materializing a line, so wrapping rounds relative to the
line's own origin. The pinned DejaVu subset exercises kerning, ligatures,
combining text and an astral glyph. In the native `reflow` example, 1,000
distinct paragraphs produced 63 pages. Single-character edits near either
end reused 999 shaped/wrapped paragraphs and 62 pages; both results matched
cold geometry. This measures the kernel only. The broader text-stack comparison
and end-to-end typing-latency benchmark remain open.

The same sample with `reflow FONT.ttf --physical` produces 67 pages using
font-derived row heights, margins and paragraph spacing. One-character edits
at either end reused 999 paragraph layouts and 66 physical page placements;
all row positions and paragraph geometry matched cold layout.

`docx_reflow` times a different operation: opening a DOCX, previewing a
source edit and encoding bytes, then reopening and laying out the selected
preview. A 1,000-paragraph `python-docx` sample reused 999 paragraph layouts
and 21/22 physical pages. The preview and warm reopen together took about
94 ms on one local run, versus less than 1 ms for kernel-only edits in the
synthetic sample. These are observations, not latency guarantees.
[#98](https://github.com/ReinderVosDeWael/rocx/issues/98) tracks a working-text
loop that reflows without encoding a package per keystroke.

## Where the boundary goes

| Owner | Contract |
| --- | --- |
| `rocx` | Own the immutable DOCX snapshot, typed inspection, edit eligibility, transactions and package preservation. |
| `rocx-layout` | Project supported content into flow order, resolve display properties, shape and wrap text, paginate, and return geometry with source positions. Depend on `rocx` in this direction only. |
| Editor or viewer | Supply fonts, paint positioned glyphs, convert screen coordinates to page coordinates, manage selection, input methods, undo and document versions; submit edits to `rocx`. |

Start from `ImportedDocument`, its ordered `BodyBlock`s and structured inlines,
not concatenated paragraph text: a break or an opaque object can disappear
in that projection. `src/editor/layout.rs` inspects document properties;
page and line geometry are a different product. Inventory the public section,
paragraph, run and style reads against the first fixtures. If a required value
is inaccessible, add the narrow typed read to `rocx` rather than parsing XML
again or depending on the MCP transport. An authored-document adapter can
follow when there is a consumer; it should feed the same flow algorithm.

## Incremental layout kernel

A long-lived `LayoutSession` owns bounded caches across document revisions;
each layout result is immutable. The kernel lays a block into an available
area and returns a fragment plus a continuation if the block did not fit.
Page layout repeatedly calls this operation. Keep glyph and line geometry
relative to its fragment. A page places a fragment by reference and offset.

| Cached product | Inputs determining reuse |
| --- | --- |
| Shaped paragraph | Text, resolved shaping styles and boundaries, direction, script/language, selected font bytes/face/size/features and shaping policy. Cache cluster offsets relative to the paragraph. |
| Line layout | Shaped paragraph, available width, paragraph metrics and wrapping policy. Store line breaks, finalized glyph positions, caret stops and heights. Finalize or reshape boundary-sensitive glyphs for the chosen breaks. |
| Page fragment | Remaining flow input consumed by the page (including any lookahead used to decide a break), incoming continuation, page constraints and pagination policy. Store placements and outgoing continuation. |

Compare canonical inputs for equality; a hash accelerates lookup. Keep
source anchors in a per-revision side table, never in shared geometry. Map
paragraph-local offsets to current anchors even for cache hits on duplicate
paragraphs. Use validated old-to-new block correspondence for checkpoints;
if correspondence is ambiguous, restart earlier. Reuse a whole suffix only
when the remaining flow inputs match and the incoming continuation matches
at a corresponding boundary. V1 continuation identifies the next paragraph
and line, active section geometry and pending paragraph spacing. Extend the
state when adding keep rules, repeated stories or footnotes.

Set a byte budget per session and evict least-recently-used cache entries.
Live snapshots retain referenced fragments independently. Count cold work,
hits, pages recomposed and retained bytes. A cold run uses the same kernel
with reuse disabled; it is the oracle for incremental results.

## Native and browser execution

Use one Rust kernel and session implementation, linked directly on desktop
and compiled into the editor's Wasm module for the web. Keep document and
layout handles in the same instance so a hit can target a live editor snapshot.
Rust can borrow page data; expose versioned session/snapshot handles and
owned, packed per-page buffers to JavaScript. Request visible pages in batches.
Include the layout revision in queries and responses so an older worker reply
cannot paint over a newer edit. Release obsolete snapshots explicitly.

The browser host may run the session in a dedicated worker without Wasm
threads or shared memory. Use the same font bytes, fallback order, shaping
policy and layout units on either host. Paint the engine's glyph placements;
Canvas `fillText` is not a positioned-glyph backend. Qualify a browser
painter on the first slice using font outlines or a glyph atlas. Keep JS
UTF-16 input/IME conversion at the boundary, separate from scalar source
offsets and visual caret stops. Run the click/edit/reflow fixture in an
actual browser worker and in native Rust; compare geometry and source queries.

## First supported profile

One section, one column, horizontal left-to-right body paragraphs, explicit
page size and margins, one supplied font face, a known font size, left alignment,
empty paragraphs, ordinary spaces, explicit line breaks and automatic page
breaks. Include mixed run boundaries within a word: a run is not a line-breaking
opportunity. Freeze default line height, paragraph spacing and overlong-word
behavior in the first fixture specification. Start with fixed-point physical
coordinates (for example 1/64 pt); convert twips at the adapter and apply zoom
only when painting. Font bytes and face index are inputs, not machine settings.

Return pages containing line bounds, baselines, positioned glyphs, font
identities and source spans. Report unsupported input with a source location.
For v1, refuse authoritative geometry for a document outside the profile:
silently dropping a table would give every subsequent paragraph a false
position. Distinguish missing fonts from unsupported document features.

## The editor contract

- A point query takes a page and local coordinates and returns a caret stop,
  or no hit outside text. A stop records the original paragraph anchor,
  Unicode scalar offset and upstream/downstream affinity (one logical boundary
  may appear at the end of a line and the start of the next).
- Grapheme boundaries govern user-visible stops; shaping clusters govern glyph
  placement. Neither glyph indices nor UTF-8 or JavaScript UTF-16 indices are
  `rocx` offsets. Carry an explicit mapping through shaping. A selection query
  returns rectangles per visual line, including for wrapped text.
- Geometry belongs to a particular input snapshot and font configuration.
  Reject stale or foreign positions. Only offer an edit for a source location
  accepted by the corresponding `rocx` operation: being drawable is not an
  edit permission. After an edit, open the resulting snapshot, lay it out
  again and obtain fresh anchors. Persistent identities are not a prerequisite.

## Working-text first slice (#98)

A draft is scoped to one eligible direct body paragraph in an immutable
opening. It may have one plain run with exactly one text element, or no runs
at all. A drawable paragraph is not necessarily editable. Reuse native
scalar-edit eligibility and single-line XML text validation at the source
boundary. Defer split runs: a flat text splice has no way to preserve
right-hand run ownership at a boundary across successive revisions.

Validate both selection endpoints against the current draft geometry before
normalizing a reversed selection. Reject stale or foreign endpoints, a
different paragraph, or a scalar offset inside a grapheme. A collapsed
selection inserts; a nonempty selection replaces or deletes. Reflow using
the existing session caches without calling DOCX preview, encoding or
reopening. Publish only a successful draft and its geometry together.
Collapse the selection after the insertion, advancing to the next legal
stop if the splice joins graphemes. A validated no-op and a rejected edit
retain the text, revision and selection. Cancel restores the original text
with a fresh revision and clears selection.

Export requires the active revision and is read-only. Return the retained
input bytes if the draft text equals the original. Otherwise submit one
scalar replacement or insertion against the original anchor through `rocx`
and encode once. Never use draft-relative coordinates for that transaction.

Qualify the same edit trace in native Rust, installed Python and browser
Wasm, including astral text, combining marks, delete-to-empty and reinsert,
rejected edits, stale positions and cancel. Compare warm geometry with cold
layout and measure reflow separately from export. Compare complete export
bytes with a direct native transaction, then inspect text and untouched ZIP
payloads independently.

In one release-mode run of `docx_reflow --working 999` on the 1,000-paragraph
sample, the in-memory edit and reflow took 78 µs, reusing 999 paragraph
layouts and 21 of 22 pages. Explicit export took 30 ms. Reopening the
export with an empty cache produced the same geometry. These measurements
are illustrative, not latency guarantees.

## Feature coverage after the working-text slice

Use the [all-features catalog](../examples/ALL_FEATURES.md) as the inventory,
not as a claim of layout support. For each visible feature, qualify typed
projection, geometry or an explicit display policy, and cross-host consumer
parity. Reject unsupported input if ignoring it could change the layout.
Package preservation, authoring callbacks, edit reports and metadata are
not page geometry; leave those with `rocx` or the host unless they affect
what is displayed.

| Order | Feature family | Prerequisite and first gate |
| --- | --- | --- |
| 1 | Resolved run and paragraph formatting | [#99](https://github.com/ReinderVosDeWael/rocx/issues/99): pin one face; combine inherited/direct sizes, line metrics, and cache keys without splitting graphemes or wrapping at equivalent run boundaries. |
| 2 | Font choice, scripts, tabs, justification and decorative paint | Resolve style/default/theme precedence and font fallback; verify shaping, bidi caret order, and selectable logical text separately. |
| 3 | Break policy, sections, columns, headers, footers and page borders | Add keeps, widows, explicit breaks and section continuation; qualify page-dependent story and border selection and preserved checkpoints. |
| 4 | Lists and tables | Resolve counters, labels and styles; use independent fixtures for cell grids, merges, row fragmentation and repeated headers. |
| 5 | Links, fields, revisions, controls, comments and notes | Establish display policies and source-mapped overlays; qualify footnote reservation and repagination. |
| 6 | Inline and floating objects | Start with measured inline images; qualify shapes, text boxes, charts, fractions, then wrapping and stacking of anchored objects. |

These are dependency gates, not a requirement to wait before preparing
independent fixtures or paint implementations. Record smaller issues as
each contract is defined.

### Completion gates

- Record a tested layout or display policy for each layout-relevant feature
  in the all-features catalog, including interactions that affect placement.
  If a feature is deliberately excluded, document the exclusion and verify
  that the engine rejects it rather than silently misplacing content.
- Qualify pagination, caret movement, selection, editing, and package
  preservation against independent fixtures and a representative Word and
  LibreOffice document corpus. Compare cached reflow with fresh layout and
  full export bytes across Rust, installed Python, and browser Wasm.
- Measure cold open, edit reflow, and cache memory on large documents, and
  publish the supported profile and measured limits before stabilizing
  the layout APIs. Land all required fixes and qualification changes on
  the default branch. PDF export is outside this assignment.

### Guarded feature slices

For [#154](https://github.com/ReinderVosDeWael/rocx/issues/154), an
explicitly splittable fixed-grid row may flow across pages in whole
visual cell-line bands. Preserve logical row and cell identity while
exposing each fragment's half-open band range. Keep body hit testing
separate. Mixed repeated headers, vertical merges, and explicit minimum
row heights are outside the first splitting profile.

The [#50](http://forgejo.home/reinder/rocx/issues/50) omitted-row subset
uses the same split pagination, not an inferred keep-together flag. Require
zero vertical cell insets, one effective cell text size, and matching,
contiguous line positions on each independently wrapped band. Reject rather
than stretching any cell's line advance or assuming continuation margins.
Keep selected conditional styles and the existing split combinations guarded.

For [#156](https://github.com/ReinderVosDeWael/rocx/issues/156), direct
two-level decimal definitions supply `%1.` and `%1.%2.` with fixed
gutters. Per-instance counters advance in body order; a new parent resets
the child, and an orphan child is rejected. Numbering-only changes repaint
labels without invalidating cached body placement. The
[#49](http://forgejo.home/reinder/rocx/issues/49) increment generalizes the
same guarded cumulative templates to nine contiguous levels. Reject items
with skipped ancestors and clear descendant state on ascent. Explicit
restart rules, multilevel overrides, mixed formats, and style-linked lists
remain guarded.

For [#159](https://github.com/ReinderVosDeWael/rocx/issues/159), select
one face per paragraph in an opt-in sized, single-section Latin profile.
Match an exact caller-supplied face name against equal direct `ascii` and
`hAnsi` declarations. Unqualified text uses the primary face. Reject
unknown names, absent glyphs, mixed effective faces in a paragraph, and
inherited or theme face selection. Existing single-face openings retain
their current behavior. Bind font bytes to each session and key shaping,
metrics, and outline lookup by face identity. Qualify with fonts of
different units per em and colliding numeric glyph IDs, checking both
face-only reflow and package-preserving edits.

For [#45](http://forgejo.home/reinder/rocx/issues/45), compose the guarded
inherited and direct Latin face cascade with `NextPage` section geometry in
an explicit two-face opening. Limit it to ordinary body runs and line
breaks, including empty boundary paragraphs and their inherited metrics.
Do not admit stories, tables, numbering, other rich inlines, or odd/even
starts through this profile. Keep the sized sectioned and single-section
direct-face openings unchanged. Test a style-only face change across
different section dimensions, unchanged-section reuse, and later-section
preview bytes using pinned faces in Rust, Python, and Wasm.
The follow-up accepts literal inherited `w:eastAsia` and `w:cs` names along
with an equal explicit Latin pair, only for affected paragraphs containing
printable ASCII and ordinary line breaks. No catalog entry is needed for
those unused slots. Reject non-ASCII text in such paragraphs until routing
is implemented; keep font hints, direct non-Latin slot declarations,
and forced script modes guarded. Reuse the existing sectioned face opening
and compare the Writer-derived probe to its Latin-only control.

The named sectioned body and primary-face margin routes may retain a
well-formed inherited `w:szCs` only with this same printable-ASCII proof.
Check every referenced story, not just the variants painted at open.
Do not apply any complex-script metrics. On these same printable-ASCII
paths, admit the exact inherited catalog `w:lang` tuple (`en-US`, `en-US`,
`ar-SA`), apply the active Latin language at shaping time, and key cached
shapes and wraps by language. Keep other language declarations, direct
complex-script sizes and forced script modes guarded. No proofing
UI or dictionary hyphenation is added.

The guarded minor-Latin theme increment is limited to that same named
sectioned ASCII path. Read the main part's unique internal theme
relationship and verify the literal minor Latin typeface against the
catalog label and supplied index-zero font metadata. Guard direct and
overlapping literal/theme declarations rather than assuming precedence.
Keep other theme requests, overrides, embedded fonts, fallback and script
routing outside this increment. Verify the synthetic exact-face case
against literal-reference geometry, hits, paint, cache reuse and edit
bytes; do not count a substitute or synthesized face as Cambria evidence.

For [#169](https://github.com/ReinderVosDeWael/rocx/issues/169), a final
break-only run after ordinary text sets the existing physical break
boundary before the next eligible paragraph in the same section. Do not
add a glyph, row, scalar, or caret stop. Keep the source paragraph
read-only and preserve the break markup on an edit to its successor.

For [Forgejo #41](http://forgejo.home/reinder/rocx/issues/41), admit direct
`both` alignment only on ordinary Latin sectioned body paragraphs. Choose
natural-width line breaks before distributing integer slack across interior
U+0020 gaps. Keep final and hard-ended rows natural and preserve scalar
stops and page placement. Key the materialized wrap by mode, not the shape.
Keep inherited justification, nonbody text, gutter line numbering and rich
inline combinations out.

For #99, start with an explicit size-aware profile so the legacy uniform
projection keeps its caller-supplied-size behavior. Resolve physical style
parts on the `rocx` side; feed scalar ranges and sizes into shaping rather
than passing XML into the kernel. Coalesce adjacent equal-size spans before
shaping so they preserve ligatures and kerning across source runs. Reject a
size change inside a grapheme in the first slice. Build break opportunities
from paragraph text, not from the span list. Use per-line maximum ascent,
descent and leading of contributing spans; empty lines use the resolved
paragraph size. The browser must paint with each glyph's resolved size,
and any effective size change must invalidate cached shaping even if text
and page metrics did not change.

For [#105](https://github.com/ReinderVosDeWael/rocx/issues/105), add an
opt-in opening for single-column `NextPage` sections, including omitted
section type (the default). Each section requires explicit page dimensions
and margins and starts a fresh sheet. Keep a real empty boundary paragraph
and its caret; reject an actually empty final range. The section's typed
body range is authoritative, and a boundary paragraph belongs to the
section it terminates. Body indices and scalar offsets stay global and
paragraph-relative, respectively.

Report each physical page's section ordinal and page specification. Shape
paragraphs independently of section assignment, wrap at the owning
section width, and validate cached page placement against geometry and
section bounds. If an earlier section gains a page without shifting body
ranges, unchanged later sheets can reuse their page-local rows. Initially
retain native one-shot previews against the original source; section-aware
working drafts, stories, and other transition types are later slices.

[#107](https://github.com/ReinderVosDeWael/rocx/issues/107) paints default
header/footer stories, including inherited references, as read-only margin
layers. Fit them at the owning section's width without changing body flow.
Direct left, center and right paragraph alignment is resolved from the
physical story part but placed per line at each effective section's width.
The story remains read-only; do not infer inherited alignment or accept
justification, and keep the existing band bounds and variant selection.
The [direct RGB story increment (#48)](http://forgejo.home/reinder/rocx/issues/48)
accepts only explicit six-digit RGB on ordinary story runs. Map scalar spans
to glyph spans independently at each effective section width, reject boundaries
inside a shaped cluster, and keep paint out of body geometry and hit testing.
Automatic, theme and inherited colors, other run effects, and richer story
content remain guarded.

[#109](https://github.com/ReinderVosDeWael/rocx/issues/109) supports one
direct decimal level (`%1.`) per concrete numbering instance, with an
explicit numbering tab at the hanging indent's text origin. Recompute
counters in body order; ordinary paragraphs and page/section breaks do not
reset them. The tab fixes the text origin on all rows so a label-only
change can reuse cached body wraps and page placements. Rebuild the label
paint from current counters even on cache hits. Labels are not source
text and are excluded from caret and selection geometry.

The sectioned list resolver can follow one reciprocal numbering-style
alias from an explicit body `numId`. The alias supplies no levels;
one plain numbering style selects a single owner with explicit levels
in an inversely linked abstract. Body instances still own their own
counters. Missing styles, cycles and chained aliases stay guarded.

Resolve concrete overrides by their declared level, independent of
element order. Reject duplicate slots and preserve the counters of
other concrete instances. Geometry-preserving replacements may use
guarded numeric formats. Use the replacement start unless that slot
also supplies `startOverride`. Zero starts require an unlinked
multilevel decimal counter. Match start overrides and replacement
levels against the typed numbering projection.

When `w:multiLevelType` is absent, infer the depth from the contiguous
levels starting at zero. If a level names a paragraph style through
`w:pStyle`, require that the styles part contain one matching
paragraph style. This association does not apply the style to the
paragraph or replace its direct `numPr`.

For a contiguous multilevel definition, each numeric level may use
decimal, Roman or Latin letters. Accept the current-level token or
a cumulative prefix of all ancestor and current tokens, each
followed by a period, with the existing left alignment and tab
suffix. An explicit `isLgl` paints that level's placeholders in
decimal without changing counters or formats at other levels.
Unqualified templates, other suffixes and multilevel bullets stay
guarded.

An explicit `lvlRestart=0` preserves that level's concrete counter
when an ancestor advances. A positive `lvlRestart` resets it only
when the named one-based ancestor occurs in the same instance.
Neither retains its old branch's ancestor context: a skipped
ancestor still rejects. Guard same-level and forward triggers.

An unformatted single literal bullet with no level indent can use
the relationship-selected default tab on its first body row; its
continuations remain flush with the margin. Validated reciprocal
owner, shared concrete instance and alias may select that level.
A positive start override has no effect on a literal bullet. Keep
conflicting body indents and tab stops guarded.

The same default-tab rule applies to an exact unformatted level-0
decimal `%1.` or lower-Roman `(%1)` declaration. A directly selected
reciprocal style owner may replace that level without changing its
first-row geometry. An alias does not inherit concrete overrides
from a style-owned target.

On an unformatted left-aligned level-0 label without explicit
indents, the separator may be a default tab, one shaped space, or
nothing. Only the first row moves. For space and nothing use the
measured label advance, check that its outline does not cross the
body origin, and keep the separator out of the source text.
For the same default-indent profile, center and right alignment use
half the label advance and the full advance before the margin anchor,
respectively. They do not move the first-row tab. Reject labels whose
ink falls outside the physical page; logical alignment and authored
indent combinations remain guarded.

In the left-to-right multilevel profile, a level with no `w:pPr`
can use this same first-row gutter. Resolve logical start/end to
left/right. An unlinked instance can replace another default-gutter
level's alignment and separator; other instances retain their own
gutter and counters. Explicit body indents and tabs still reject
for these default-gutter levels.

A multilevel level can also declare only `w:ind`, with `w:left`
and an optional hanging indent. The hanging indent anchors the
label, and continuation rows use `w:left`. A generated space or
no separator follows the resolved label advance; an implicit tab
uses the first default stop past the anchor and label advance.
The replacement level uses its own indent rather than inheriting
missing indent fields from the abstract level. Keep off-page ink rejected.

The implicit-gutter multilevel profile admits direct bold or italic
label toggles separately from body formatting. Shape and paint only
the effective label in the matching pinned face. Bold uses the
Book/Bold pair; italic uses Rust/Python `with_numbering_oblique` or
JavaScript `withNumberingOblique`, followed by sized section import.
An absent face, a combined bold-italic request, or other label-run
formatting rejects instead of falling back.

In the sized section profile, a read-only cell with one direct
level-0 decimal paragraph can use an explicit tab at its hanging
indent. Numbered cells require whole rows without repeated headers,
vertical merges or exact height. Counters run in source cell order
within a table, with concrete IDs distinct from the body and from
other tables. Paint the label only on the first cell line and keep
the label and cell text out of body source hits.

The same level-0 decimal profile can paint ordinary text paragraphs in
headers and footers. Each selected relationship part has its own
counter stream. Repeat its existing labels across sheets and section
inheritance; repetition does not advance counters. Do not convert
the labels or story text into body hits.

An explicit-indent numeric label may end the current counter with
`)` or enclose it in `(` and `)`. Only the current level's
placeholder is allowed in these shapes. The stored numeric value and
format still feed descendants' dotted templates; a level's legal
display request changes its own placeholders, not the stored format.

For [#111](https://github.com/ReinderVosDeWael/rocx/issues/111), add direct
`keepNext` links. A chain includes the paragraph after the last link and
ends before an explicit `pageBreakBefore` or a section boundary. When the
chain fits on a fresh sheet but not at its current start, move it; when it
cannot fit fresh, use existing row splitting and `keepLines`. An oversized
chain may split before a shorter suffix that fits. Compute capped fresh-sheet
requirements from the current wrapped geometry without repeatedly walking
the whole chain. Cached pages must revalidate these requirements for group
starts inside their rows as well as for their first deferred row.

The next pagination slice, [#113](https://github.com/ReinderVosDeWael/rocx/issues/113),
will add explicitly enabled `widowControl`. Evaluate legal split points
before committing a page so adjusting a one-row continuation does not
leave row gaps or stale cache checkpoints. Keep inherited/default Word
widow settings outside that slice.

For [#115](https://github.com/ReinderVosDeWael/rocx/issues/115), start with
fixed-grid inline tables. Wrap plain cell text at each explicit cell width
minus cell margins. Reserve each physical row's height using the tallest
cell and move a row as a unit if it fits only on a fresh sheet. Reject rows
that cannot fit, auto-fit, merges, nested or floating tables, and other
unsupported properties. Keep editable paragraph indices keyed to original
body slots, even where a table occupies a slot. Store cell paint geometry
separately from body navigation, and support table-only sheets without
fake text rows or carets. Cache cell wraps by width and effective text
format, and include table row height and placement in page matching.

The pinned Book/Bold table opener composes one fixed grid across guarded
`NextPage` sections. Reuse the uniform-line split policy for absent row
properties, and compose enabled header/footer variants with the Book face
in separate bands. Keep both layers out of body edits. Unpinned faces,
active table styles, explicit split requests, and unqualified section
geometry still reject.
Qualify placement and cache dependencies in the shared kernel while the
guarded import and independent `python-docx` fixture are prepared separately;
then wire the same table paint query through Python and Wasm.

For [#117](https://github.com/ReinderVosDeWael/rocx/issues/117), extend fixed
tables only with direct horizontal `gridSpan`. Track each cell's column
interval; require exact grid coverage and `tcW` matching the covered width.
Reuse one cell text layer at that union width. Vertical merges, legacy
horizontal merge markers, and omitted grid columns remain unsupported.

[#119](https://github.com/ReinderVosDeWael/rocx/issues/119) keeps a direct
leading header group with its first data row, then repeats the group's
paint on continuation sheets. A cached continuation depends on both its
own rows and the leading header rows, even if the header has not changed
height. Repeated paint has source table row identity but no text carets.

For [#121](https://github.com/ReinderVosDeWael/rocx/issues/121), validate
vertical continuations by their exact column intervals. Paint text only
at the restart; grow the last covered row if the merged cell is taller
than the available region. Place overlapping row intervals together and
reject groups that cannot fit on a fresh sheet or cross a repeating
header boundary. This slice does not split a cell across sheets.

For [#123](https://github.com/ReinderVosDeWael/rocx/issues/123), support a
direct positive `atLeast` row height. Apply it before resolving merged
cell deficits and preparing repeated headers; reject exact and automatic
height rules in this slice. Keep cell text top-aligned and use the larger
row extent for cache validation and pagination.

For [#50](http://forgejo.home/reinder/rocx/issues/50), admit direct positive
`exact` heights in otherwise eligible fixed-grid tables without split rows,
repeated headers, or vertical merges. Measure each cell at its actual grid
width with its margins; reject when the natural line boxes, ink, and margins
exceed the requested height. Use the declared height for page fit and row
placement, without clipping, scaling or vertically shifting text. Prove
the one-layout-unit pagination and clipping boundaries independently,
compare warm and cold snapshots, and use the same fixtures to compare
geometry, diagnostics and a following-paragraph preview across hosts.

For the next [#50](http://forgejo.home/reinder/rocx/issues/50) slice, admit
direct physical `w:tblPr/w:jc` left, center, and right only for rectangular
fixed grids with whole, content-sized rows. Offset the grid within the
owning section's body width by zero, half the spare width rounded down
in layout units, or all the spare width. Offset every cell and text origin
equally. Alignment must not change wrapping, row height, page fit, or body
navigation; pages that contain a shifted row must not reuse stale table
placement. Directional or inherited alignment, indentation, floating
positioning, and alignment combined with spans, repeated headers, split
rows, or explicit heights remain outside this slice.

For [#125](https://github.com/ReinderVosDeWael/rocx/issues/125), project
direct body run RGB colors without putting them in shaping or page keys.
Rebuild the paint mapping from current source spans. Reject supported
color boundaries that cut a shaped cluster rather than shaping it
differently, and keep theme color resolution and nonbody stories out of
the first slice.

For [#127](https://github.com/ReinderVosDeWael/rocx/issues/127), resolve
first and even header/footer slots by kind and variant. A section's
direct title-page flag takes precedence on its first sheet; otherwise
use the even slot when even/odd stories are enabled and the physical
one-based sheet number is even. An absent effective variant is blank.
Do not include per-sheet story selection in the body cache key.

For [#129](https://github.com/ReinderVosDeWael/rocx/issues/129), honor direct
`oddPage` and `evenPage` starts in later sections. A parity sheet belongs
to the preceding section's page geometry, but has no authored layout or
caret stops. Insert it when publishing the physical page sequence, not
into the section's reusable row checkpoints. First/even stories use
the final physical sheet numbers.

For [Forgejo #47](http://forgejo.home/reinder/rocx/issues/47), paint guarded
direct section borders without changing the body box, row checkpoints,
selection, or source scalars. Space is in points and is measured from the
paper edge to the outer stroke edge (`page`), or from the body margin to
the inner stroke edge (`text`, default). Strokes extend inward from paper
or outward from the body box, respectively. On a missing adjacent side,
the span stops at the paper edge or body margin; at a corner, the horizontal
edge paints over the vertical edge. Stroke size is in eighths of a point.
Only explicit RGB single and dashed edges are projected; the demo uses a
fixed visual dash pattern, not a claim of Word-exact dash phase or corner
rendering. Honor `firstPage`, `notFirstPage`, and default `allPages` per
section, without painting synthesized parity sheets. Reject out-of-sheet
strokes, collapsed spans, art, theme/automatic colors, and shadow/frame or
other opaque settings. Reject text-relative borders with effective margin
stories, including inherited ones: the profile does not resolve the border
settings that determine whether to surround header or footer text. Columns
remain a separate pagination slice.

[#131](https://github.com/ReinderVosDeWael/rocx/issues/131) starts with
direct relationship-selected HTTP(S) hyperlinks in body text. Preserve
their source scalars in the normal row stream and expose read-only
page regions separately. Reject unsupported link structures and
cluster-cutting boundaries; never follow or fetch a target as part of
layout. Link target changes should not invalidate positioning.
Allow one ordinary standalone line-break run between two nonempty
segments of a direct external link. Its scalar is the same newline as
the unlinked control. Each visual region retains the same full source
range. Alternatively a single standalone tab in the direct external
link may use one explicit left stop in an otherwise ordinary paragraph.
Retain the advance and both caret stops of the unlinked control, with
one contiguous link region. Linked page breaks, default and aligned
tabs, and owner-local story links stay outside this text slice. For
a direct external hyperlink whose only child is a guarded picture run,
retain the verified destination with its drawing placement. Preserve
the media relationship and extent independently. Do not create scalar
link regions, hit targets, or automatic actions in the page SVG.
The demo can inspect one sheet's body, picture and margin-story
destinations out of band. Only a trusted click or keyboard activation
of a destination button opens the displayed HTTP(S) URL. Inspecting,
opening, hitting or repainting a sheet must not navigate or fetch it.

For [#51](http://forgejo.home/reinder/rocx/issues/51), allow direct,
same-paragraph bookmark pairs in the sectioned
body profile. Require unambiguous IDs and names, ordinary text runs, and
valid shaped caret boundaries. Expose half-open body scalar ranges separately
from paint and cache keys. Allow overlaps and nesting; report by start
marker order regardless of end marker order. Block previews in bookmark paragraphs and verify
that an unrelated preview preserves the markers. The next slice admits
direct `w:anchor` text hyperlinks whose exact destination is one of those
guarded body bookmarks. Expose the source and destination endpoints separately
from external regions, hits and paint. Reject unresolved links, mixed
relationship/anchor targets and story links. Verify that previews protect
both paragraphs and preserve their markup across unrelated edits. A
collapsed bookmark is a point with equal scalar endpoints and no selected
text. It can be a direct link destination without moving the source caret.
The demo's explicit keyboard jump focuses and scrolls the destination;
it does not follow or fetch a URL. Admit cross-paragraph ranges only
across consecutive ordinary body paragraphs in one section. Endpoints
retain their own paragraph and scalar, and covered paragraphs stay
read-only. Defer cross-section ranges and column-scoped markers.

Expose guarded direct comment ranges as read-only metadata. Pair starts,
ends, adjacent reference runs and relationship-owned definitions by ID.
Support crossing ranges within or across consecutive ordinary body
paragraphs in one section. Keep all covered paragraphs read-only and
retain each endpoint's paragraph. Check shaped endpoints and preserve body ink and hits. Expose
comment paragraphs separately as plain runs with direct bold and ordinary
line breaks; do not paint balloons or evaluate story content. Preserve
the untouched comment part and markers in neighboring previews.

For [#133](https://github.com/ReinderVosDeWael/rocx/issues/133), begin with
paragraphs containing just one plain embedded inline PNG. Reserve its
declared extent as a non-text body item, and send its package-selected
media through a separate renderer layer. Holding dimensions fixed,
changing PNG contents should not invalidate body placement. Defer mixed
text/image rows, cropping, transforms, external media and floating objects.

For [#55](http://forgejo.home/reinder/rocx/issues/55), extend only this
image-only profile to sequential grayscale/RGB JPEG. Require an internal
image relationship, matching package MIME and a bounded, decodable JPEG.
Validate each distinct media part once per opening and retain the original
payload for MIME-specific paint. The declared extent, not pixel dimensions,
drives placement. Keep format and media bytes out of placement keys.
The next #55 slice also admits GIF87a/GIF89a with a single opaque,
non-interlaced frame exactly covering the logical screen, a global palette,
and no extensions. Validate the palette indices, LZW end code, exact pixel
count, and trailer before exposing the untouched asset. Keep frame offsets,
local palettes, transparency, animation, other formats, crop, transforms,
and floating positions outside the profile.

For [#135](https://github.com/ReinderVosDeWael/rocx/issues/135), support an
explicit `atLeast` paragraph line height. Reserve the greater of the
direct minimum and the font row's natural height. Retain baseline and
caret bounds from the font; use the reserved height throughout page fit,
keep rules, widow/orphan checks, and cache lookahead.

For [Forgejo #44](http://forgejo.home/reinder/rocx/issues/44), admit explicit
direct `auto` values at or above 240 in the single-section sized profile.
Scale the pinned natural line advance once, keeping the original hit box
and line wrapping; the additional height goes into the row reservation.
Keep the multiplier in physical placement state, not in shape or wrap
keys, and normalize 240 to the unchanged single-line style. Do not infer
an omitted rule or admit inherited or clipping line spacing in this slice.

The sectioned #44 follow-ups reuse the same placement for inherited body
spacing. Resolve explicit nonnegative twip gaps and complete line pairs
through the selected style ancestry and direct overrides. In the named
opener, take the natural advance from each paragraph's effective face,
including empty paragraphs. Physical header/footer parts remain separate:
reject effective inherited spacing rather than applying body spacing to a
story or ignoring its defaults. Keep automatic gaps, rich style geometry
and spacing with trailing inline page breaks outside this slice.

For [#137](https://github.com/ReinderVosDeWael/rocx/issues/137), emit
solid direct single underlines as separate per-page paint. Use the pinned
font's underline position and thickness scaled to the run size, and the
run's text color. Keep decoration out of shaping and pagination keys.

For [#140](https://github.com/ReinderVosDeWael/rocx/issues/140), start
with direct left tab stops on left-aligned unindented sectioned body
paragraphs. A tab has a scalar range and advance but no glyph. Shape
the text on either side independently from the stop positions. Keep stop
positions with the wrapping inputs. Reject fallback stops, leaders, and
tabbed hard rows that would require soft wrapping.

The first [#46](http://forgejo.home/reinder/rocx/issues/46) increment adds
center and right stops to that profile. Select the first authored stop
ahead of the current pen. Align the following field's shaped advance
midpoint or end, stopping at the next tab or hard row end. Reject a
placement that leaves no positive selectable advance; do not try later
or implicit stops. A stop's position and alignment both belong to the
wrap key, not the shape key. Decimal, bar, clear, logical alignment,
inherited stops, leaders, and tabbed soft wrapping stay guarded. A
separate settings-only case uses the next positive multiple of the
explicit `w:defaultTabStop` interval from the paragraph start. Round the
result, not the interval, and keep it in the wrapping key. No fallback
interval is used in paragraphs with authored stop lists.

For [#141](https://github.com/ReinderVosDeWael/rocx/issues/141), show
eligible stored results of direct simple `DATE` and `TIME` fields as
ordinary scalar text without evaluating the instruction. Mark their
paragraphs read-only and keep instruction-only changes out of layout
keys.

For [Forgejo #52](http://forgejo.home/reinder/rocx/issues/52), extend
the same policy to one guarded complex-field form: direct sibling runs in
a single body paragraph with a begin marker, one bare `DATE` or `TIME`
instruction run, a separator, a nonempty text cache, and an end marker.
Reject dirty, unbalanced, cross-paragraph, or non-text fields. Instruction
and marker runs add no scalar offsets. A preview edit
to an ordinary neighboring paragraph preserves the field markup.

A separate #52 increment admits bare `AUTHOR`, `TITLE`, and `SUBJECT`
in both guarded forms. Display the saved cache even when the package's
current core property differs. Reject arguments, switches and dirty
caches. Bare simple and complex `PAGE` and `NUMPAGES` use the same stored-text rule
only with an explicitly locked clean cache. Neither pagination nor
editing a neighboring paragraph updates that cache.
An explicitly locked, clean body `REF Name` with one unquoted bookmark
name also paints its stored cache. Do not resolve the name, follow it,
or replace the cache with current bookmark text. Reject REF switches,
extra arguments and unlocked caches; leave story REF outside the profile.
Direct body results in both encodings also admit direct RGB and one
nested same-encoding level when both fields explicitly lock the saved
result. The inner field contributes only saved text and paint, even when
the current date or document metadata differs. Keep mixed encodings,
deeper nesting, other rich formatting, story nesting, TOC and arbitrary
instructions guarded; do not evaluate, refresh or navigate any field.

For [#48](http://forgejo.home/reinder/rocx/issues/48), the sized sectioned
profile also admits simple bare `AUTHOR`, `TITLE`, and `SUBJECT` caches
in the selected physical header or footer. The original story width,
read-only band and no-body-hit rules still apply. Simple `PAGE` and
`NUMPAGES` require explicit locking and display the untouched saved result
on every sheet that selects the part. Do not evaluate any fields or admit
complex or named-face story fields.
Guarded text links in default, first and even header or footer slots use
the selected story part's relationships. Return read-only story-local regions without changing
story ink, body positions or scalar link regions. Inherited bands
retain the selected owner's URL even when another part uses the same ID.
Verify owner identity again after a body edit shifts section starts to
different sheets. Internal and rich story links stay guarded.

For [#143](https://github.com/ReinderVosDeWael/rocx/issues/143), show
plain direct insertions and omit direct deletions in the final-text
view. Scalar coordinates count only displayed text. Mark paragraphs
with revisions read-only and leave all revision markup in the package.

For [#54](http://forgejo.home/reinder/rocx/issues/54), the separate pinned
weight-pair profile checks one direct `w:b` run with an optional trailing
`w:rPrChange` recording the opposite direct weight. It shapes with the
current weight only. Keep the one-section, 12 pt, printable ASCII and
regular flank restrictions. Final-view source text supports hit and selection
queries, but preview edits in the tracked paragraph fail. Keep other run
and paragraph revisions guarded.

For [#145](https://github.com/ReinderVosDeWael/rocx/issues/145), start
with unbound direct inline plain-text controls. Render stored text and
refuse preview edits in their paragraphs. Do not resolve custom XML
bindings or placeholders; leave control metadata out of layout keys.

For [#54](http://forgejo.home/reinder/rocx/issues/54), admit direct inline
drop-downs only when an explicit `w:lastValue` selects a unique nonempty
value with a single-line label exactly matching the one unformatted
cached text run. Reject inconsistent caches and richer forms; do not
resolve or change the selection. Keep the same read-only paragraph policy
and exclude unused labels from layout keys. Admit the authored multiline
plain-text form separately: one unformatted run of text and ordinary
`w:br` leaves. Count each break as one displayed scalar. Preserve explicit
lock values without affecting layout or making unlocked controls editable.
Do not flatten formatted runs, nest other inlines, or reinterpret
page/column breaks inside a control. The
[formatted-cache record](FORMATTED-CONTROL-CACHE-RECORD.md) captures the
catalog's bold cache rejection and the face authority, mixed-face metrics,
and source/painter checks required before admitting it.

For [#147](https://github.com/ReinderVosDeWael/rocx/issues/147), start
with a measured plain footnote block on the sheet containing its
reference. Treat note paint as a separate story and qualify how its
reservation affects body fit and cached lookahead before adding
continuations or custom marks.
The first profile has one trailing reference on one left-aligned body row,
one ordinary note entry with a plain paragraph, and default numbering.
Keep and widow rules are refused in these documents during this slice.

[#152](https://github.com/ReinderVosDeWael/rocx/issues/152) allows one
distinct reference per eligible paragraph, up to 64 per document. Number
in reference order, regardless of source IDs or entry order. Reserve all
notes on the sheet, with a gap before each note. A candidate row must fit
with its own note as well as notes already placed. The page cache compares
reservation heights only; note ink and marker numbers are repainted.

[Forgejo #53](http://forgejo.home/reinder/rocx/issues/53) starts with
document-wide continuous footnote numbering in those existing bands.
Accept an authored decimal start and decimal or Roman format, checking the
last counter before shaping. Use the same formatted label in the trailing
body marker and note text. Check advances and ink in the remaining trailing
width and reject markers that do not fit on one row. Marker shape/wrap reuse
keys include its text and available width as usual; body wrap keys are
unchanged. The page cache still depends on reservation heights, not the
formatted label. Per-section/page restarts, alternate placement, custom
marks, special entries, continuations and endnote flow are separate work.
The next guarded increment allows up to eight nonempty unformatted direct
paragraphs in one ordinary footnote. Only the first paragraph has the leading
note mark; later paragraphs start unmarked in the same band. The entire band
reserves space and moves with its body reference; an oversized note is
rejected rather than split or partially painted. Paragraph formatting and
rich inline content remain unsupported. Ordinary `w:br` and `w:cr` between
nonempty text runs or leaves advance a note-local hard row without creating
a new paragraph or a body scalar offset. Reject page/column breaks, active
clear, and empty hard rows. The note band remains unsplittable.

For [#150](https://github.com/ReinderVosDeWael/rocx/issues/150), direct
single-level `upperRoman` and `lowerRoman` reuse the decimal fixed
tab/gutter contract. Counters run from 1 to 3999 and label changes do
not enter body cache keys.

For [Forgejo #49](http://forgejo.home/reinder/rocx/issues/49), direct
single-level `upperLetter` and `lowerLetter` reuse that gutter. Repeat the
letter at each rollover (`Z.`, `AA.`, `BB.`) and bound generated labels to
32 letters before shaping. Case changes repaint labels without modifying
body geometry, scalar offsets, or the source numbering part. The direct
single-level `bullet` slice reuses that gutter with the catalogs' literal
`•` (U+2022) and a matching explicit `num` or `left` tab. Its positive
start is validated, but it does not allocate or increment a counter.
Require glyph coverage and fit in the pinned face. Keep other characters,
picture bullets, font overrides, explicit restarts, style links, and
broader multilevel numbering separate. Allow one positive level-0
`w:startOverride` without a replacement level on a single-level decimal
instance. Other instances sharing the abstract retain their own starts.

For [#55](http://forgejo.home/reinder/rocx/issues/55), the standalone picture
profile also admits bottom-up, uncompressed 24-bit BMP. Require the related
package part to be `image/bmp`; check that the full four-byte-padded rows
match both the declared file length and the actual media bytes. Keep the
same body slot, intrinsic extent, placement keys and no-body-hit policy as
PNG/JPEG/GIF. Compression, palettes, alternate BMP headers, mixed
inlines and floating objects stay guarded.

The baseline TIFF slice accepts classic little-endian, one-directory
8-bit RGB in one complete contiguous, uncompressed strip. The paint asset
is a BMP derivative with an 8 MiB distinct-part budget per opening.
Separate paint bytes from original package media and retain the same
geometry, preview and hit policy. Other TIFF variants stay guarded.

Direct `a:srcRect` cropping of a standalone picture accepts nonnegative
integer insets below 100 percent and a nonempty source rectangle.
Stretch only that rectangle to the declared viewport in both painters.
Crop-only changes reuse placement and do not alter media or add text
hits. Axis-only `flipH` and `flipV` switches mirror an uncropped picture
inside the same region without changing source media or geometry.
Direct 90°, 180°, and 270° rotations of a square picture paint within
the same region and preserve its declared extent. Preserve explicit
zero as metadata. Keep non-square rotation, arbitrary angles, active
rotation with crop or flip, and active flips combined with crop guarded.

### Standalone inline ellipse (#56)

The [independent fixture](../crates/rocx-layout/tests/fixtures/inline-ellipse.md)
isolates one textless solid sRGB ellipse in its own direct body paragraph.
The raw guard requires the authoring compiler's locked canvas, without
outline, effects, adjustment values, or active group/shape transforms.
The outlined ellipse in the all-features catalog is outside this subset.
The guard measures the intrinsic box from matching declared and transform
extents in EMU and checks it against the typed projection.

The atomic drawing path validates inherited defaults and reserves the
ellipse as a non-text item with its original body block index. Its bounds
and fill are separate page paint. No ellipse
pixels should produce a body text hit, caret, selection, or text edit;
navigation skips the slot and an edit to adjacent text preserves the drawing.
Validate exact fit, one-unit spill and unchanged placement on recolor,
with native, installed Python, Wasm and browser paint parity.

The [Writer-authored witness](../crates/rocx-layout/tests/fixtures/application-corpus/writer-inline-ellipse.md)
measures visible ink from the unmodified DOCX in Writer. That fixture
instead uses a WPS choice and VML fallback under `mc:AlternateContent`,
where the native opener currently fails closed. Its declared and shape
transform heights differ after rounding. Qualify branch selection and
extent handling separately; the locked-canvas measurement does not
justify admitting this form.

### Standalone stacked fraction (#56)

The [independent controls](../crates/rocx-layout/tests/fixtures/math-fraction.md)
exercise a single direct inline `m:oMath` in its own body paragraph.
Only an unformatted stacked `m:f` with 1–16 ASCII digits in each operand
can use this profile. The caller supplies the static TrueType MATH
face; there is no font discovery or resolution of the package math font.
Use that face's MATH fraction constants and actual operand ink bounds
to place the baselines and rule. Reserve one box in body flow and
report its placement separately, without creating body hits, carets
or edit offsets. Compare warm/cold layout and preserve untouched OMML
on neighboring edits. Keep linear, mixed, styled, nested, display math
and active `smallFrac` settings guarded. Writer text bounds distinguish
the controls but do not qualify Word geometry.

### Standalone column chart (#56)

Admit a relationship-selected workbook-free clustered column chart in
a direct body drawing paragraph. Require one literal series and the
modeled crossing axes, without custom bounds, styling, legends or data
sources. Limit categories and text to the
[guarded plot profile](../crates/rocx-layout/tests/fixtures/column-chart.md).
Reserve the declared extent, use a deterministic signed zero axis and
pin labels to the supplied face. Paint gridlines under the bars and
axes/labels above them, clipped to the declared box. Keep label glyphs
and plot bounds separate from body text, selection and caret offsets.
Preserve the original chart and relationship when exporting neighboring
edits. Writer observations do not establish desktop Word fidelity.

### Labeled inline shapes (#56)

Admit a standalone locked-canvas rectangle or ellipse with identity
transforms, solid RGB fill, an optional solid RGB outline, and a single
centered explicitly sized regular RGB label. Shape the label with the
pinned static face. Reject text that does not fit inside the box's
conservative interior. Paint fill and outline below the label, clipped
to the declared extent. Keep labels out of body text, hit and caret
geometry. Wrapped text boxes remain guarded.

### Formatted inline DrawingML text boxes (#56)

For a direct body locked-canvas `a:txSp`, reserve the declared extent.
Support one to four left-aligned paragraphs with one regular upright
run each, explicit 6–36 pt size and solid RGB. Use the pinned font
and the default DrawingML insets. Center the stack of line boxes
vertically; use the pinned face's rounded ascent and descent per
run, enlarged if necessary to contain actual glyph bounds. Reject an
oversized line or stack instead of wrapping or shrinking. Clip paint
to the box and keep the separate label glyphs out of source hits,
selections and edits. Writer's WPS text boxes are a separate format;
this profile does not admit WPS markup.

### Foreground page-relative floating text box (#55, #56)

Allow a single standalone locked-canvas text box in a drawing-only
body paragraph. Accept nonnegative explicit page offsets, `wrapNone`,
foreground paint, no cell layout, and an extent entirely within the
sheet. Use the same text layout and clipping as the inline box. Leave
the empty anchor paragraph in normal body flow and place the box on
the anchor's sheet after pagination. Neither the box's label ink nor
its bounds adds source offsets; body hits still use body geometry, and
the anchor paragraph is read-only. Other floating objects, wrapping,
multiple drawing stacking, and WPS remain guarded.

## Delivery order and exit tests

1. **Qualify the text stack.** Compare a composed Rust shaper + Unicode break
   libraries with an integrated text stack such as Parley. Use one redistributable
   pinned font and the same inputs: ligature, combining mark, astral character,
   long word and a word split across runs. Choose the smallest approach that
   exposes cluster mappings and positioned glyphs, builds on Rust 1.88 and the
   repository's Wasm target, and works without system font discovery. Record
   measured results and license before adopting dependencies.
2. **Paginate and draw.** Generate a two-page fixture independently with
   `python-docx`; include a line that exactly fits and one that spills.
   Assert source coverage, expected break offsets, page count and baselines
   with pinned fonts. Use a debug painter that consumes the returned glyph
   positions without measuring text again. Verify native and Wasm geometry;
   keep a rendered sample for human inspection. Word or LibreOffice samples
   can reveal differences; they do not define portable pixel-exactness.
3. **Close the edit loop.** Hit both sides of a wrap, select across lines,
   and insert text in an eligible plain paragraph using `TextInsertion`
   (`src/editor/ranges.rs`). Reopen and verify the intended source text,
   changed wrapping and rejection of the old position. Test an empty paragraph,
   a combining sequence with no internal caret stop, and an unsupported table.
   Ship this slice before adding another document feature. At public API
   promotion, expose the same geometry, diagnostics and position semantics in
   Rust, Python and JavaScript and update bindings, catalogs and parity checks.
4. **Qualify incremental reflow.** Build the caches alongside their producers
   in steps 1–3. Compare warm and cold geometry and source queries after edits
   near the start and end, width and font changes, duplicate-block insertion,
   and forced eviction. Check reuse counters as well as output equality.
   Benchmark typing latency, pages recomposed and live/cache memory separately.

After the edit loop, prioritize the first user's documents: inherited styles
and font fallback, bidi and complex scripts, paragraph keep rules, lists,
tables with row fragmentation, and repeated headers/footers each need their
own fixtures. Decide between wider DOCX fidelity and lower typing latency
using those documents and the measurements from step 4.
