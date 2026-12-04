# Read-only numbered table cells (#49)

The fixed-grid fixture has two numbered body paragraphs surrounding
two table rows on different pages. Each column has its own concrete
numbering ID, so the rows paint `4.`/`4.` and `5.`/`5.` independently
of the body sequence `4.`/`5.`. The authored 14 pt gutter shifts cell
text, including continuations. Each label appears once and neither
cell glyphs nor labels create body hits or source offsets.

The variants differ only in the body's `numId`. Sharing a concrete
ID between the body and a table still rejects. The neighboring
body edit preserves the table markup and the complete numbering part.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_numbered_table_cells.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-numbered-table-cells-*.docx
cargo test --locked -p rocx-layout --test numbered_table_cells
```
