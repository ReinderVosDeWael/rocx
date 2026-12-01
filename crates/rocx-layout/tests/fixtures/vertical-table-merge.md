# Fixed-grid vertical table merge fixture (#121)

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_vertical_table_merge.py`
with python-docx 1.2.0 to verify reproducible bytes, python-docx readback, and
raw OOXML. Add `--generate` to regenerate. The generator starts from the
independent rectangular table helper, not rocx. To validate the package with
the repository's cached ECMA-376 schemas, run:

```sh
python3 -B tools/validate_ooxml.py --schema-dir "$ROCX_SCHEMA_DIR" \
  crates/rocx-layout/tests/fixtures/physical-vertical-table-merge.docx
```

Body slots 0, 1, and 2 are `Before`, the fixed-grid table, and `After`.
Both 800-twip columns have matching explicit cell widths, and all four
cell margins are 40 twips. Both source rows explicitly set `w:cantSplit`.
Each physical cell has a single direct plain paragraph:

| Source row | Left | Right |
| --- | --- | --- |
| 0 | `Delta Delta Alpha`; `w:vMerge w:val="restart"` | `Right` |
| 1 | Empty paragraph; `w:vMerge` with omitted `w:val` (continue) | `End` |

python-docx exposes the restart text in both logical left cells. The raw
continuation is empty and must not create a second painted text layer.

## Expected geometry

The single section is 2200 × 1550 twips with 200-twip margins on each
side and no gutter. At 64 layout units per point, the body is 5760 units
wide and 3680 high. Cell insets are 128 units on each side, leaving 2304
units of text width in each column.

At Normal's 12 pt size, the pinned `../fonts/DejaVuSans-subset.ttf` has
2048 units/em, ascent 1901, descent −483, and no line gap. Rounding ascent
and descent separately gives a line height of 713 + 181 = 894 units.
Independent HarfBuzz shaping puts `Delta` plus a space at 2293 units and
`Alpha` at 2184. Both adjacent pairs exceed 2304 (`Delta Delta` at 4342,
`Delta Alpha` at 4477).
The restart thus wraps at scalar offsets 6 and 12 into three lines, with
the spaces retained at the ends of the first two lines. `Right` and `End`
each need one line.

Both rows start at a natural height of 894 + 2 × 128 = 1150 units
from their unmerged right cells. The merged content needs
3 × 894 + 2 × 128 = 2938 units, so the last covered row takes the
638-unit deficit. The placed row heights are 1150 and 1788 units.

`Before` plus the first row alone would fit (2044 units), but `Before`
plus the inseparable two-row group does not (3832 > 3680). The group
fits on a fresh page, but `After` does not fit below it for the same
reason. Expect three pages: `Before` alone, the two-row table alone,
and `After` alone. On the table page, the row tops are 640 and 1790
units in page-local coordinates, and the restart is painted only once.
These are independent layout expectations, not layout-engine output.
