# Direct paragraph keep-lines (#104)

`physical-keep-lines.docx` was generated with python-docx 1.2.0, without
using rocx. From the repository root, in an environment with python-docx:

```sh
python3 crates/rocx-layout/tests/fixtures/generate_keep_lines.py --generate
python3 crates/rocx-layout/tests/fixtures/generate_keep_lines.py
```

The second command is read-only. Both modes reopen the document with
python-docx, inspect the ZIP and the main and style XML parts separately,
and compare the full fixture bytes to a fresh generation. Core timestamps,
ZIP entry order, timestamps and file modes are fixed.

## Source and expected layout

Each paragraph has exactly one plain text run. Normal supplies 12 pt text
and no paragraph properties. There are no forced breaks, widow-control or
keep-with-next flags, indents, or paragraph spacing overrides.

| Body paragraph | Text | Direct paragraph property | Expected line ranges (scalar offsets, end exclusive) | Line widths (1/64 pt) |
|---:|---|---|---|---|
| 0 | `Alpha Delta` | None | `[0, 6)`, `[6, 11)` | 2428, 2049 |
| 1 | `Bravo Foxtrot Gamma` | `<w:keepLines/>` (true) | `[0, 6)`, `[6, 14)`, `[14, 19)` | 2482, 2930, 3033 |

With `keepLines`, page 0 contains only paragraph 0 (two rows), and page 1
contains only paragraph 1 (three rows). Clearing the flag leaves wrapping
unchanged: page 0 now holds both lines from paragraph 0 and the first two
from paragraph 1; page 1 holds only paragraph 1's last line.

| Flag on paragraph 1 | Page 0 `(paragraph, line)` | Page 1 `(paragraph, line)` |
|---|---|---|
| True | `(0, 0)`, `(0, 1)` | `(1, 0)`, `(1, 1)`, `(1, 2)` |
| Absent | `(0, 0)`, `(0, 1)`, `(1, 0)`, `(1, 1)` | `(1, 2)` |

## Metrics and native cross-check

The document has one section and one column, without headers or footers.

| Metric | Twips | Points | 1/64 pt |
|---|---:|---:|---:|
| Page width and height (each) | 1600 | 80 | 5120 |
| Left, right, top and bottom margins (each) | 200 | 10 | 640 |
| Body width and height (each) | 1200 | 60 | 3840 |

The pinned `../fonts/DejaVuSans-subset.ttf` has 2048 units/em and horizontal
ascent, descent and line gap of 1901, −483 and 0 font units. At 12 pt (768
layout units), separately rounded ascent and descent give 713 and 181 units:
each row is 894 units high. The body fits four rows (3576 units), but not
five (4470 units). After paragraph 0, 2052 units remain: enough for two rows
but not all three of paragraph 1 (2682 units).

The native `pages` example confirmed the ranges, widths and page assignments
above for both `open_pages` and `open_sized_pages`, using the original
fixture and an in-memory copy with the direct property removed by python-docx.
The fixture was not saved by rocx.
