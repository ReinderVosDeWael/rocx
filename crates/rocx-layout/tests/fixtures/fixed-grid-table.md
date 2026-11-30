# Physical fixed-grid table fixture (#115)

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_fixed_grid_tables.py`
with python-docx 1.2.0 to verify the checked-in bytes, or add `--generate`
to regenerate them. The verifier compares Python readback with raw XML.

Body slots 0 and 2 are plain paragraphs (`Before`, `After`). Slot 1 is
a fixed table with two 800-twip columns, matching explicit cell widths,
40-twip insets on all four sides, and two explicit `cantSplit` rows.
There are no merges, borders, styles, or repeated table headers on the
table. The only effective text format is Normal's 12 pt Latin size.

The 720-twip text width of the first cell is expected to wrap `Alpha Delta`
onto two rows. The first table row then fits on an empty sheet but not
after `Before`; the next table row can share a sheet with `After`.
Expect one sheet with no editable body text. This is a test expectation,
not a result used to generate the fixture.
