`images/` contains tiny synthetic red 24×12 images generated using Pillow
(PNG/JPEG/BMP/TIFF at 144 DPI; GIF at its default 72 DPI). No user data is
included. `sample_zero_dpi.png` checks the documented 72-DPI fallback for
zero-valued PNG density metadata.

## python-docx editor fixture

`imported-editor.docx` is saved by python-docx, not by rocx or desktop Word.
It contains a formatted body paragraph with an empty run, bookmark endpoints,
and a two-run external link; a separate table insertion anchor; and two sections
with an inherited default header containing a two-run external link.
The saved package lets tests use the original input without regenerating it.

To regenerate it from the repository root:

```sh
uv run --with python-docx==1.2.0 --no-project python crates/rocx-core/tests/fixtures/generate_imported_editor.py
```

`imported-table-cells.docx` is a separate python-docx fixture for physical
table-cell identity. It includes matching text in a body paragraph and across
tables, rows, cells, and paragraphs; a cell with a tab, line break, bookmark
endpoints and a two-run external hyperlink; and a nested table followed by a
direct paragraph and an empty paragraph.

```sh
uv run --with python-docx==1.2.0 --no-project python crates/rocx-core/tests/fixtures/generate_imported_table_cells.py
```
`imported-entry-stories.docx` is a checked-in fixture for the MCP Rust unit
tests. It includes relocated note parts, overlapping lexical IDs and a
comment containing an opaque table. Regenerate it from the repository root:

```sh
PYTHONPATH=tests/mcp uv run --no-project --with-requirements tests/mcp/requirements.txt \
  python -c 'from pathlib import Path; from test_stdio import make_entry_source; make_entry_source(Path("crates/rocx-core/tests/fixtures/imported-entry-stories.docx"))'
```
