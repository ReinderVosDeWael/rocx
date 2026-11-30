# Direct paragraph page breaks (#102)

`physical-page-breaks.docx` was generated with python-docx 1.2.0, without
using the layout engine. From the repository root:

```sh
python3 crates/rocx-layout/tests/fixtures/generate_page_breaks.py --generate
python3 crates/rocx-layout/tests/fixtures/generate_page_breaks.py
```

The second command is read-only. Both modes reopen the package with
python-docx, separately inspect `word/document.xml` and `word/styles.xml`,
and compare the complete ZIP bytes to a fresh generation.

## Source and expected pages

Each body paragraph has one plain text run. There are no inline page breaks
or rendered-break markers. Normal supplies 12 pt text and no paragraph
properties; there are no inherited page-break flags.

| Body paragraph | Text | Direct `w:pPr` child | Expected page (zero-based) |
|---:|---|---|---:|
| 0 | `First` | `<w:pageBreakBefore/>` | 0 |
| 1 | `Stay` | `<w:pageBreakBefore w:val="0"/>` | 0 |
| 2 | `Next` | `<w:pageBreakBefore/>` | 1 |
| 3 | `Last` | Absent | 1 |

The first flag does not insert a leading blank page. The later flag moves
paragraph 2 to the second page even though its row fits on the first page.
Paragraphs 1 and 3 follow ordinary flow. The expected row paragraph lists
are `[[0, 1], [2, 3]]`; clearing only the flag on paragraph 2 yields
`[[0, 1, 2, 3]]`.

## Metrics and cross-check

The document has one section and one column, without headers or footers.

| Metric | Twips | Points | 1/64 pt |
|---|---:|---:|---:|
| Page width | 1600 | 80 | 5120 |
| Page height | 1680 | 84 | 5376 |
| Left, right, top, and bottom margins (each) | 200 | 10 | 640 |
| Body width | 1200 | 60 | 3840 |
| Body height | 1280 | 64 | 4096 |

The pinned `../fonts/DejaVuSans-subset.ttf` has 2048 units/em and horizontal
ascent, descent, and line gap of 1901, −483, and 0 font units. At 12 pt,
rounding ascent and descent separately gives rows of 894 layout units with
no leading. Four rows need only 3576 units, so height cannot account for a
break before paragraph 2. The native `pages` example at 12 pt confirmed one
row per paragraph and the expected two-page assignment in both bound
profiles (`open_pages` and `open_sized_pages`).

For source-preservation checks, compare unchanged draft export directly to
the original DOCX bytes, not to a python-docx re-save. For an edited copy,
check the direct flags in `word/document.xml` separately from byte equality
of untouched ZIP part payloads. A native `working_text` example export
retained all three direct flags, changed only the main XML payload, and
left the fixture bytes intact.
