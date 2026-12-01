# Physical table row fragments (#154)

Independent python-docx fixtures contain `Before`, a fixed-width two-column
one-row table, and `After` in body slots 0, 1 and 2. The 1600-twip table
has two 800-twip grid columns and cell widths, zero direct cell margins,
and explicit `w:cantSplit w:val="0"`. There are no repeated headers, vertical
merges or minimum row height. Each cell has one paragraph: `A\nB\nC\nD`
and `X\nZ`. The alternate changes only `D` to `E`.

The 2200-by-1300-twip page has 200-twip margins and a 900-twip (45 pt)
body height. At the pinned 12 pt base, one 894-unit `Before` line plus
two 894-unit cell bands fits; three bands do not. Expected table fragments
are bands [0, 2) and [2, 4). This is a layout expectation, not a claim
that python-docx paginates.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_table_row_fragments.py`
to verify independent readback, raw XML, pair differences and reproducibility;
pass `--generate` to recreate. Validate both packages separately with
`python3 -B tools/validate_ooxml.py` using the repository's cached schemas.
