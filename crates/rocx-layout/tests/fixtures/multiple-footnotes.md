# Multiple footnotes (#152)

The references appear in body order `9`, then `2`; the assigned display
numbers are `1` and `2`. The note part stores the entries in the reverse
order. Both markers belong to their reference rows and are not part of
body scalar text.

- `physical-multiple-footnotes.docx`: both references and their notes fit
  on the first sheet.
- `physical-multiple-footnotes-repaint.docx`: different second note text,
  same note height and body checkpoint.
- `physical-multiple-footnotes-spill.docx`: the second note is taller, so
  it moves to the next sheet with its reference.

Only `word/footnotes.xml` differs. Run
`python3 -B crates/rocx-layout/tests/fixtures/generate_multiple_footnotes.py`
with python-docx 1.2.0 to verify the fixtures; pass `--generate` to recreate
them.
