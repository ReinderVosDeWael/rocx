# Roman list labels (#150)

Both fixtures contain two direct numbering instances sharing a single-level
definition that starts at 4. The upper-case fixture paints `IV.`, `V.`,
`IV.`, `VI.`, `V.` in document order. The alternate changes only the
number format to `lowerRoman` in `word/numbering.xml`.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_roman_lists.py`
with python-docx 1.2.0 to verify the pair; pass `--generate` to recreate it.
