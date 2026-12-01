# Minimum fixed-grid row height fixture (#123)

The generator uses python-docx 1.2.0. Run
`python3 -B crates/rocx-layout/tests/fixtures/generate_minimum_table_row_height.py`
to verify reproducible bytes and raw markup, or add `--generate` to replace
the checked-in fixture.

The second table row declares `w:trHeight` with `w:hRule="atLeast"` and
`w:val="700"`. Its natural height is 1150 layout units; the minimum makes
it 2240. The page body holds 2720 units, so the 894-unit `After` paragraph
cannot follow that row on the same sheet. The table and both body
paragraphs retain the same original identities as the fixed-grid fixture.
