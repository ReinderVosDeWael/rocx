# Formatted stored control text (Forgejo #54)

## Terminal control checkpoint

On the numbering stack at `c7793246`, the unmodified catalog template
regenerated with the SHA-256 below. The separate Book/Bold opener
reached body block 2 and rejected the terminal control because there
was no trailing regular run. After admitting the terminal position,
the same bytes reached body block 3 and rejected `w:ins`. This is a
first-diagnostic probe; it does not qualify the catalog theme face,
revisions, or the full template.

The independent `terminal` fixture removes only the ordinary ` now`
run from the bold witness, leaving `See ` and the locked bold cache.
There is no zero-length regular face span after the final bold glyph.
The terminal caret remains source-mapped and the paragraph remains
read-only; a neighboring edit leaves the locked payload intact.

Generate the unchanged catalog with `all_features` as below and run
`cargo run --locked -p rocx-layout --example catalog_weight_probe -- control <catalog.template.docx>`.
The same oracle's `table` mode reports first outcomes for the original
`header-shared` and `header-local` variants: at this checkpoint both stopped at
`body block 0: unsupported w:pPr in weighted table text` (#50).

## Follow-on Book/Bold probes

Every row below used the unchanged Rust catalog template with the SHA-256
in the next section. Both the core editor and all-features catalog continue
to preserve the authored cache and revision markup.

| Change tested with the pinned opener | First remaining rejection |
| --- | --- |
| [#237](http://forgejo.home/reinder/rocx/pulls/237): terminal control | `body block 3: unsupported w:ins in locked control profile` |
| [#241](http://forgejo.home/reinder/rocx/pulls/241): separate direct text revisions | `body block 4: unsupported w:moveFromRangeStart in locked control profile` |
| [#242](http://forgejo.home/reinder/rocx/pulls/242): one same-paragraph move pair | `styles: unsupported w:spacing in w:pPr` |
| Inherited spacing control with 200 twips after and auto 276 | `styles: unsupported inherited run property w:szCs` |
| Inactive inherited complex size under the ASCII guard | `styles: unsupported inherited run property w:lang` |
| Inherited English in the shaping cache | `styles: unsupported w:rFonts attribute w:asciiTheme` |
| Exact minor-theme relationship and pinned-family match | `styles: theme requests Cambria; locked control requires the pinned DejaVu Sans pair` |

The independent controls qualify the guarded features with the Book/Bold
pair only. The template's actual 11 pt minor Latin theme is Cambria. The
spacing probe neither supplies those fonts nor changes the default-sized
opener used for the full #57 audit.

## Exact catalog blocker on `3d412d9`

The untouched Rust `.template.docx` (SHA-256
`198d5a66e9c9917da390b6d22f7ddee6eb108b366b765ce69ed97986a4b9c514`)
fails cold `open_sized_section_pages` at
`body block 2: inline 1: expected ordinary unformatted stored text`.
`template-control` is a direct inline, unbound, single-line **plain-text**
content control (`w:sdtPr/w:text`, no `w:multiLine`), not a rich-text
control, a drop-down, or a field. `w:lock w:val="sdtLocked"` is already
accepted. Its one cached run contains `w:rPr/w:b w:val="1"` and
`w:t xml:space="preserve"` with `old controlled value`. It follows a
regular direct run with `Template plain-text control replacement: `.

The catalog's Latin run defaults request `minorHAnsi` and 22 half-points.
The theme's minor Latin family is Cambria; the font table declares no
embedded faces and the package supplies no font bytes. The catalog layout
audit instead pins caller-provided DejaVu Sans Regular at 12 pt as its opener
input. That input is neither a weight mapping nor evidence for Cambria
metrics. The two checked-in fonts are regular faces from **different**
families (DejaVu Sans Book and the Noto Sans Regular derivative). The
opt-in named catalog maps a distinct family name to a single immutable
face at index zero; there is no weight role or guaranteed matching bold face,
and the named sectioned profile itself rejects `w:sdt`. No OS lookup or
synthetic emboldening is qualified.

## Boundaries at the original checkpoint

- The raw bridge admits `w:sdt` only in `SectionedTableFlow`.
  `inline_controls::verify_shape` calls `stored_fields::verify_plain_text`
  for single-line caches. That guard requires only `w:t` children inside a
  stored run, so `w:rPr` never reaches the plain-run verifier. The ordinary
  body run allowlist also rejects `w:b`. Neither guard nor any field,
  drop-down, or multiline rule has changed.
- `ResolvedStoredInline` passes text, kind and source inline index, not
  cache-run formatting. The later text projection flattens it into body
  scalar order at paragraph default size and marks the whole control
  paragraph read-only in the bound editor. A future slice needs a validated
  source span for the direct bold cache; merely dropping `w:rPr` or
  widening the shared stored-text guard would paint it regular.
- Shaping and its cache use a **paragraph** face slot, and the shaper's
  fixed-point scale uses a single face's UPEM. Physical row metrics likewise
  use one face and the row's effective size. The shared SVG painter looks up
  every glyph on a body row in that paragraph's face. A small viable slice
  first needs explicit immutable regular/bold face authority (including
  size, family and any allowed substitutions), face-qualified shaping and
  scalar spans, face-aware metrics for mixed rows, and renderer lookup by
  glyph or glyph span. Neither a decoration nor a paint-only face change
  satisfies the shape, advance, hit, and pagination contracts.
- Before admitting direct bold on this control type, compare regular and
  genuine bold outlines/advances, including a numeric glyph-ID collision,
  mixed regular/bold ink in the same row, and glyph offsets for ligatures
  and boundaries (reject cuts inside a grapheme). Check wrapping near a
  one-unit fit, line metrics and page placement, scalar hits/carets and
  selection on both sides of the span, and cache separation from the
  regular-only control. Test missing or wrong face and unsupported
  formatting failures before geometry; keep the whole control paragraph
  read-only, and verify exact neighboring preview bytes across Rust,
  installed Python and Wasm with independently decoded browser ink.

## Native witnesses

The independent `python-docx` regular/bold pair uses `sdtLocked` and the
same single-line cache `Afi`, between direct `See ` and ` now`. Regeneration
verifies that the only payload difference is the inserted
`<w:rPr><w:b w:val="1"/></w:rPr>`. Both fixtures pass Transitional schema
and OPC validation (nine covered parts each). Native sized sectioned layout accepts
the regular control, with cache `[4, 7)` and paragraph end 11, and refuses
preview insertions on both sides and replacement of the cache. It rejects
the bold witness at the corresponding `body block 0: inline 1` diagnostic
without a snapshot. The named sectioned opener rejects both at `w:sdt`.

A neighboring **core editor** save on both witnesses and the untouched
catalog input preserved the entire `<w:sdt>` byte for byte, including the
original cached bold run and `w:sdtPr`. Independent readback found the
requested `!` in the adjacent paragraph, and the part inventory and all
payloads except `word/document.xml` were unchanged. The regular layout
preview also accepts an edit to its following paragraph and retains the
original control line geometry. The bold sources cannot be edited through
layout because admission fails; the core preservation check is not a
layout preview, glyph qualification, or admission of the template's later
markup.

```bash
set -euo pipefail
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo test --locked -p rocx-layout --test inline_plain_text_controls
cargo build --locked -p rocx -p rocx-layout --example all_features --example catalog_admission
cargo build --locked -p rocx --bin rocx
(
  scratch=$(mktemp -d /tmp/opencode/rocx-control-cache.XXXXXXXX)
  trap 'rm -rf -- "$scratch"' EXIT
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
  export TMPDIR="$scratch"
  target/debug/examples/all_features "$scratch/catalog.docx"
  target/debug/examples/catalog_admission \
    crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf \
    "$scratch/catalog.template.docx" \
    crates/rocx-layout/tests/fixtures/physical-inline-locked-text-control{,-bold}.docx
  uv run --offline --no-project --with 'python-docx==1.2.0' python -B \
    crates/rocx-layout/tests/fixtures/generate_inline_plain_text_controls.py \
    --editor target/debug/rocx --template "$scratch/catalog.template.docx"
)
```
