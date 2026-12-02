# Explicit automatic line spacing (#44)

`physical-auto-line-spacing-single.docx` and `physical-auto-line-spacing-multiple.docx`
are independently authored with python-docx. Their payloads differ only at
`word/document.xml`'s `w:spacing/@w:line` (`240` vs `300`, with explicit
`w:lineRule="auto"` in both). The short sheet fits different numbers of rows
without altering text, wrapping, or the coordinates inside a caret box.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_auto_line_spacing.py`
with python-docx 1.2 to compare exact regenerated files; add `--generate`
to rebuild the fixtures. These are layout witnesses, not Word screenshots.
