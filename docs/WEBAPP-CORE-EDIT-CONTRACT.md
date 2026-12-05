# Webapp contract: replace one reviewed DOCX passage

This is the local preservation slice of the [web editor plan](WEB-EDITOR-PLAN.md):
open an existing DOCX, review one replacement, accept it, and download the
exact accepted bytes. No pagination, general typing-to-DOCX sync, or provider
required. The current `/api/open` flattens descendant paragraphs (including
table cells) and extracts a leading `Title`; the UI joins the remaining strings
into one editable surface. `/api/export` builds a new DOCX from plain text.
Neither that surface's paragraph numbering nor its export is usable for a
preserving edit ([import/export](../tools/serve_editor_demo.py#L100),
[projection](../tools/serve_editor_demo.py#L163), [UI](../javascript/editor-demo/App.svelte#L174)).

## First implementation: loopback + existing Python binding

1. Add an opt-in source-bound response to `/api/open`; leave the text-copy
   response intact. Read the bounded raw upload once, keep immutable bytes in
   a bounded, tab-scoped local session, hash those bytes with SHA-256, and open
   them with `rocx.editor.ImportedDocument.open(data)`. Mint a fresh opening ID
   even for identical bytes and a new revision ID on each head transition.
2. In the existing XML projection, build a slot map **before** flattening.
   To make both parsers select the same part in this slice, require one
   package-level `officeDocument` relationship, internal, with literal target
   `word/document.xml` (optionally prefixed with `/`), no case aliases for
   that member or `_rels/.rels`, and one `w:body`. Other safe layouts fall
   back; do not guess when package resolution is ambiguous.
   Enumerate the `w:body`'s immediate element children
   (not comments/text nodes), excluding `w:sectPr`, exactly as
   [Rust `ImportedDocument::open`](../crates/rocx-core/src/editor.rs#L602) does.
   Tables, opaque elements and controls occupy slots. While visiting each
   projected `w:p`, only a direct child has its own slot. Verify the
   direct-child count against `doc.body`; for a candidate require
   `isinstance(doc.body[slot], BodyParagraph)` and exact equality of the two
   projections at that **already known** position. A mismatch is read-only,
   not a reason to find a matching string elsewhere. The extracted leading
   title stays read-only and still consumes its slot if direct; a filename
   fallback has no slot. A cell, nested paragraph or placeholder never
   inherits its containing block's address.
3. Render separate inert DOM rows, not `page.textContent = paragraphs.join(...)`
   or a mutable `innerText` snapshot. Candidate rows use exactly `p.text`
   in one text node, with wrapping only in CSS; put the server-issued row ID
   on the row. Bind each ID to `(opening, revision, sourceSha256, bodyIndex)`
   internally. A row ID is a locator, not authority or a core anchor; never
   serialize a Rust/Python/JS anchor. Require both selection endpoints in the
   same candidate text node. No core path from a dirty text-copy draft.

| Host | Existing calls after resolving the original slot |
| --- | --- |
| Python (use first; requires the native `rocx` extension in the demo environment) | `doc = ImportedDocument.open(data)`; `p = doc.body[body_index]`; `doc.preview([], text_ranges=[TextRangeEdit(p.anchor, start, end, replacement)]).to_docx()`. [`body` property](../crates/rocx-core/src/adapters/python/editor.rs#L3254), [`preview`](../crates/rocx-core/src/adapters/python/editor.rs#L3478), [`to_docx`](../crates/rocx-core/src/adapters/python/editor.rs#L2080). |
| Rust (native worker) | `ImportedDocument::open(&bytes)`, `BodyBlock::Paragraph(p)` from `doc.body()[body_index]`, `doc.preview_edits(EditBatch { ranges: &[TextRangeEdit { target: p.anchor.clone(), start, end, text }], ..EditBatch::default() })?.to_docx()?`. [Runnable digest/text-check example](../crates/rocx-core/examples/reviewed_replacement.rs). |
| JS/Wasm (browser-only alternative) | Public `rocx-docx`: `const doc = await openDocx(bytes)`; `const p = doc.body()[bodyIndex]`, check `p.kind === "paragraph"`; `doc.preview({textRanges: [{target: p.anchor, start, end, text: replacement}]}).toDocx()`. [Declarations](../javascript/types/inspection.d.ts#L457), [parity case](../javascript/tests/parity/editor.mts#L950). Keep the source, row mapping, preview bytes and revision state in a local worker; build its view from `doc.body()` rather than trying to map an old flat response by text. This is core edit Wasm, not the narrower experimental paged-layout API. |

## Wire and validation

Example: body children `Title`, table with three cell paragraphs, preceding
direct duplicate, target `🌱 old`. The target is **body slot 3**, not
`paragraphs[4]` from the text-copy view. A source-bound open returns e.g.
`{"opening":"o1","revision":"r0","sourceSha256":"<64 hex>","rows":[{"id":"row5","text":"🌱 old","candidate":true}]}` (other rows omitted; no IDs granting edit access for read-only rows).
Use a DOM Range's ordered endpoints. In the single exact text node, reject
noninteger/out-of-bounds UTF-16 offsets, offsets splitting a surrogate pair,
and unpaired surrogates in input strings. Convert each valid offset `u` via
`Array.from(text.slice(0, u)).length`; no trimming, newline rewriting, Unicode
normalization or grapheme counting. Selecting `old` is UTF-16 `[3, 6)` and
Unicode scalar `[2, 5)`.

Proposed `POST /api/core/selection` request (server-issued row ID; `start`
and `end` are nonempty, half-open scalar coordinates in the original row):

```json
{
  "opening": "o1", "revision": "r0", "sourceSha256": "<64 hex>",
  "row": "row5", "start": 2, "end": 5, "expectedOld": "old"
}
```

- Resolve the row in that session and current head. Check the digest against
  immutable bytes, re-resolve the slot in the snapshot opened from those
  bytes, and require bounded `0 <= start < end <= scalarLength` and exact
  equality with the original slice (Python `p.text[start:end]` **after**
  the bounds check; Rust `.char_indices()` plus the terminal byte boundary).
  Reject rather than rebase. Probe the selected range with a core preview
  replacing it by itself, without encoding; the [core range guard](../crates/rocx-core/src/editor/ranges.rs#L59)
  validates actual paragraph markup and surrounding protected ranges even
  for a no-op. `has_opaque_content` or a candidate flag alone is not proof.
  Return a short-lived selection ID bound to the validated tuple.
- Then the current rewrite flow can request a suggestion, explicitly sending
  only the confirmed passage and instruction. Stage via
  `POST /api/core/preview` with `{"selection":"s1","replacement":"new"}`.
  Recheck base and selection, enforce bounded single-line XML text (no tabs
  or paragraph separators), and call core. Return
  `{"preview":"p1","outputSha256":"<64 hex>","before":"old","after":"new"}`.
  Retain the exact encoded bytes and their digest; show the deterministic
  before/after, never a model-supplied diff. Reject/cancel changes nothing.
  For an identical validated replacement retain the original bytes and
  report no change; do not create a new revision.
- Accept with `POST /api/core/accept` and
  `{"opening":"o1","revision":"r0","preview":"p1","outputSha256":"<64 hex>"}`.
  Under a per-opening lock, match the preview's owner/base/output digest
  and compare-and-swap the head. Return the committed revision and a fresh
  projection reopened from the retained bytes. Download edited DOCX by that
  committed revision, not by active DOM state, replay, or `/api/export`.
  Original download always uses the original upload. Undo, if offered here,
  restores prior bytes under a **fresh** head revision, not DOM undo.
- Return a stale conflict (409) for a superseded base/selection/preview; use
  422 for invalid ranges or unsupported targets. Neither creates a revision
  nor enables an edited download. Open, selection change, dirty draft, undo
  and accept invalidate pending review in the UI; discard late replies using
  the opening/revision and current selection generation. Closing an opening
  releases its targets and previews. Never silently fall back to text export.

## Fallback and privacy

Offer the source-bound edit only for rocx-validated, nonempty selections in
direct simple body paragraphs outside protected constructs. Title, nested
content, tables, headers/footers, fields, revisions and opaque content are
read-only for this command; untouched stories can still be preserved by a
disjoint edit. Show read-only inspection when projection or layout cannot
qualify, with exact original download for safely admitted files. If the
binding is unavailable or the file cannot qualify for core but is safe for
the legacy importer, label that path **text copy only**. Reject unsafe,
encrypted or macro-enabled inputs; signed originals stay read-only.

Reuse MCP's [typed target resolution](../crates/rocx-mcp/src/editor.rs#L450)
and [retained-preview pattern](../crates/rocx-mcp/src/session.rs#L1180), not
its stdio or file-path tools. Use an in-process binding for the local demo
or a networkless document worker for a hosted service. Keep the demo on
loopback, apply same-origin guards to source/edit routes and `no-store` to
document responses. Bound retained bytes and lifetimes; no cloud upload,
path arguments, document-triggered fetches, or payload logging. The default
offline rewrite sends nothing to a model; any separately enabled provider
receives only the explicit passage and instruction, never the package,
anchors or revision IDs. The Wasm-only path does not need a DOCX upload.

## Minimal integration matrix

Use one independently generated python-docx fixture as above, with an
untouched bold run, header, and a tab/field paragraph. Start from the
[core fixture tests](../tools/tests/test_reviewed_replacement.py); add
loopback contract tests and one real Firefox run with the offline rewrite.

| Case | Required evidence |
| --- | --- |
| Map and preserve | Select `old` after the astral scalar in the last target, with equal text also in a cell and preceding direct paragraph. Assert slot 3/scalars `[2,5)`, unchanged file/head during preview, unchanged duplicates after accept, python-docx readback, unchanged main-part non-target markup and exact other ZIP payloads. Hash the browser download and match the retained preview digest; reopen it. |
| Reject unsafe selection | Try the title, cell, protected paragraph, cross-row range, mid-surrogate offset, bad old text and bad digest. No preview/commit and original bytes unchanged. |
| Stale, reject and fallback | Reject a preview; open identical bytes as a new opening or advance the head before accepting an old reply. No mutation or stale download; a valid new review works. Without core admission, show the labeled fallback and exact original download where safe. |
