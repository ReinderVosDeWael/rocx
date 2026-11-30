# Repeated fixed-grid table header fixture (#119)

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_repeated_table_headers.py`
with python-docx 1.2.0 to verify the checked-in bytes, python-docx readback,
and raw OOXML. Pass `--generate` to regenerate the fixture. The generator
reuses the independent fixed-grid table helper, not rocx.

The source body contains `Before`, one table, and `After` at slots 0, 1,
and 2. The table has two 800-twip columns, 40-twip cell margins on all
sides, and these three physical rows:

| Row | Left | Right | Direct row properties |
| --- | --- | --- | --- |
| 0 | Hdr | Key | `w:cantSplit`, `w:tblHeader` |
| 1 | One | A | `w:cantSplit` |
| 2 | End | B | `w:cantSplit` |

Each cell contains one short line of plain text. The empty `w:tblHeader`
element is active; only row 0 has it. Repeated headers are layout copies,
not extra source rows.

The 2200 × 1250-twip page has 200-twip margins, leaving 2720 layout
units of body height. With the pinned DejaVu Sans subset, an otherwise
identical control with `w:tblHeader` removed measures each table row at
1150 units and each body line at 894 units. Two table rows fit (2300
units), but two rows and a body line do not (3194 units).

Expected pagination: `Before` and row 0; then rows 0 and 1; then rows 0
and 2; finally `After` alone. The generator verifies the saved source,
not repeated-header pagination.
