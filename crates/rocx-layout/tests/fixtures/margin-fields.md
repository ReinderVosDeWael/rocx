# Saved metadata fields in margin stories (#48)

`physical-metadata-page-stories.docx` inherits the same physical header
and footer into a second section with different width. The header's
`AUTHOR` and footer's `SUBJECT` hold `Alpha Delta` and `Footer`, deliberately
different from the current package metadata. The story ink matches
`physical-default-page-stories.docx`, including wrapping in the narrower
section. A dirty header cache is the only change in the rejecting control.

Use Rust/Python `open_sized_section_pages` or JavaScript
`openSizedSectionPages`. The saved text is read-only margin paint, not a
body hit target. The openers do not refresh instructions or caches.
Inserting `!` before `Row 8` preserves both physical story parts byte for
byte. Only bare `AUTHOR`, `TITLE`, and `SUBJECT` with clean, nonempty,
unformatted simple results are admitted. Named-face story field layout,
page-number and complex story fields remain guarded.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_margin_fields.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-metadata-page-stories*.docx
```
