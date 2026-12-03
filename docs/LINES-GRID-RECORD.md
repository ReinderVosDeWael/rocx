# Active `lines` grid witness (Forgejo #47)

This is a diagnostic on `3d412d9` (#144), not a change to admission or a
Word fidelity result. The seven original final, edited, run-text, entry-text,
entry-edits, objects, and controls catalogs still stop at
`section 2: unsupported gridMode` (zero-based section index) in the native
sectioned opener. The [three-binding audit](CATALOG-LAYOUT-AUDIT.md) records
the same first rejection.

Independent package readback finds the same authored context in all seven:
`nextColumn`, two equal columns with an 18 pt gap and a separator, vertical
centering, and every-fifth-line numbering restarting at the section. The
`lines` grid specifies `linePitch="360"` and `charSpace="-4096"`. The
labeled sample has paragraph `snapToGrid` on and its sole run explicitly off.
The guard does not qualify those properties in combination.

## Independent Writer controls

`python-docx` authors and reopens plain Latin, 12 pt DejaVu Sans documents
with a one-inch top margin. The probe verifies that paired controls change
only their intended elements in `word/document.xml`; every other package
payload is byte-identical. These are not stripped-down copies of the catalogs.
Writer 25.8.7.3 exports the originals to PDF using a new headless profile.
Poppler 25.03.0 reports word-bound boxes, not internal baselines or caret
metrics. Distances below are in points, measured from the PDF's top-left.

| Single-section input | First word `yMin` | Row advance | Sheets |
| --- | ---: | ---: | ---: |
| Explicitly disabled grid, 360-twip pitch still present | 72.014 | 14 | 1 |
| `lines`, pitch 360, paragraph snapping omitted | 74.014 | 18 | 1 |
| `lines`, pitch 480 | 77.014 | 24 | 2 |
| `lines`, pitch 180 (9 pt, below the ungridded advance) | 74.014 | 18 | 1 |
| `lines`, pitch 360, paragraph on, run off | 74.014 | 18 | 1 |
| `lines`, pitch 360, paragraph off | 72.014 | 14 | 1 |
| Disabled grid, exact 36 pt paragraph spacing | 89.664 | 36 | 2 |
| `lines`, pitch 360, exact 36 pt paragraph spacing | 83.014 | 36 | 2 |

At pitch 480 the seventh row moves from sheet 1 to sheet 2. At pitch 360
the Latin word widths do not change, and explicitly enabling paragraph
snapping, disabling only run snapping, or zeroing `charSpace` yields
identical measured boxes. Paragraph snapping off restores all the disabled
grid boxes. The 180-twip example is consistent with whole-pitch expansion,
not using pitch directly as line height. The exact-spacing pair has equal
advance but different first-row positions. Do not infer a generic rounding
or baseline formula from this face and size.

### Natural wrapping at two sizes

Six additional controls use one paragraph with 18 space-separated words,
no authored breaks, and a 144 pt text width. The 12 pt controls inherit size
from Normal; the 18 pt controls add only a direct run size. For each size,
the disabled grid, 360-twip `lines` grid, and 180-twip `lines` grid keep
identical word groups per row and the same horizontal word boxes in Writer.
The following word tops are PDF text bounds, not baselines:

| Size | Grid | First word `yMin` on each sheet | Within-sheet row advance | Rows per sheet |
| --- | --- | ---: | ---: | --- |
| 12 pt | Off | 72.014 | 14 | 7 |
| 12 pt | 360 twips | 74.014 | 18 | 7 |
| 12 pt | 180 twips | 74.014 | 18 | 7 |
| 18 pt | Off | 71.996 | 20.95 | 6, 5 |
| 18 pt | 360 twips | 79.496 | 36 | 4, 4, 3 |
| 18 pt | 180 twips | 74.996 | 27 | 5, 5, 1 |

At 18 pt the grid does not force every row to one pitch: Writer uses two
18 pt pitches or three 9 pt pitches for these controls. Reducing the pitch
changes the first row position and which words move to the next sheet, but
not the wrap opportunities. These controls distinguish pitch expansion from
fixed line height in Writer. They do not establish Word's expansion or
baseline policy.

The section controls use equal two-column sections and isolate the second
section kind. The second section authors paragraph snapping on and run
snapping off. Its grid is `lines` at 360 except in the `nextColumn` negative
control.

| Boundary | Sheet of first word after boundary | Word `xMin` | Word `yMin` | Following row advance |
| --- | ---: | ---: | ---: | ---: |
| `nextPage` | 2 | 72.100 | 74.014 | 18 |
| `nextColumn` | 2 | 72.100 | 72.014 | 14 |
| `nextColumn`, grid disabled | 2 | 72.100 | 72.014 | 14 |
| `continuous` | 1 | 72.100 | 86.014 | 14 |
| Inline column break, one section, grid disabled | 1 | 225.100 | 86.014 | 14 |

Writer actually moves the inline control to the second column, but places
the `nextColumn` **section** on the next sheet's first column and yields
identical boxes with or without its grid. This is not evidence that the
grid can be discarded, or that `nextColumn` is aliasable to `nextPage`.
The [section-type reference](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.wordprocessing.sectiontype)
describes `nextColumn` as starting in the next column. The
[line-pitch reference](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.wordprocessing.docgrid.linepitch)
describes exact paragraph spacing as an override; Writer's equal row
advances with differing first-word positions leave geometry unresolved.

## Replay and next gate

Run the probe at the repository root. Its default mode checks the Writer
version and font bytes, asserts the measured relationships and writes all
boxes to stdout; the temporary profiles and documents are removed.

```bash
export PYTHONDONTWRITEBYTECODE=1
probe=crates/rocx-layout/tests/fixtures/probe_lines_grid.py
uv run --no-project --python 3.15.2 --with python-docx==1.2.0 python "$probe"
```

With the same invocation, `--generate NEW_DIRECTORY` writes only the DOCX
controls. Open them unchanged in desktop Word, export named PDFs without
resaving the DOCX, then use `--measure PDF_DIRECTORY` for the same box
summary (without asserting Writer's results). The original PDF set without
any `soft-*` controls can still be measured; if any of those six are present,
provide all six. Record the Word build,
available fonts and export environment. No desktop Word reference was
available for this checkpoint.

To replay the independent catalog readback and unchanged native first
diagnostic:

```bash
(
  set -euo pipefail
  scratch=$(mktemp -d /tmp/opencode/rocx-lines-catalog.XXXXXXXX)
  trap 'rm -rf -- "$scratch"' EXIT
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
  export CARGO_TARGET_DIR="$scratch/target" CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0
  export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
  probe=crates/rocx-layout/tests/fixtures/probe_lines_grid.py
  cargo run --quiet --locked --example all_features -- "$scratch/catalog.docx"
  uv run --no-project --python 3.15.2 --with python-docx==1.2.0 python "$probe" \
    --catalog-stem "$scratch/catalog"
  cargo run --quiet --locked -p rocx-layout --example catalog_admission -- \
    "$(fc-match -f '%{file}' 'DejaVu Sans')" \
    "$scratch"/catalog{,.edited,.run-text,.entry-text,.entry-edits,.objects,.controls}.docx
)
```

The smallest next implementation candidate is a single-section,
single-column, plain body `lines` grid with pinned size and ordinary line
spacing, after desktop Word anchors the first-row offset, row advance and
page rollover for the on/off and pitch pairs, including the naturally
wrapped paragraphs at both sizes. Then check row placement, caret/hits and reflow across
the existing Rust/Python/Wasm APIs. Keep exact spacing, same-page section
transitions, non-top alignment, numbering and other grid modes out of that
first slice. The seven catalogs combine several of these exclusions; their
active grid must remain rejected until those interactions are measured.
