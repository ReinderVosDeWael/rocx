# Direct justification fixture pair

`generate_justification.py` uses python-docx independently of rocx. Paragraph 0
has this exact text (the line boundary is a hard LF):

```text
one two six nine seven four five blue red tan
Final words
```

Paragraph 1 is ordinary editable text `After`. Normal is 12 pt. The explicit
page width is 2300 twips, with 200-twip left and right margins; the first line
has a 200-twip first-line indent. Thus its available width is 1700 twips,
versus 1900 twips on subsequent lines. With the pinned fixture font the page
is just tall enough for one row. The long first hard-line segment wraps
at least once with ordinary Latin fonts at 12 pt; both its wrapped portions and
its hard-ended tail contain internal U+0020 spaces. The short final segment
also contains a space. Compare justified soft rows against the left-aligned
control; hard-ended and final rows should not be expanded merely because they
contain spaces. These are geometry constraints, not exact glyph widths.

The files differ only in the direct `w:jc/@w:val` token (`both` versus `left`)
in `word/document.xml`; all other package part payloads are identical.
Regenerate and verify byte determinism and python-docx/XML readback:

```sh
/repositories/rocx/.venv/bin/python -B crates/rocx-layout/tests/fixtures/generate_justification.py --generate
/repositories/rocx/.venv/bin/python -B crates/rocx-layout/tests/fixtures/generate_justification.py
/repositories/rocx/.venv/bin/python -B tools/validate_ooxml.py --schema-dir /tmp/rocx-validation-schemas crates/rocx-layout/tests/fixtures/physical-justification.docx crates/rocx-layout/tests/fixtures/physical-justification-left.docx
```
