# Direct single underline fixtures (#137)

`physical-direct-underlines.docx` uses single underlines on `See ` (default
color) and `Alpha Delta` (direct RGB `253C99`). ` now` and the second
paragraph, `After`, are undecorated. The narrow body wraps `Alpha Delta`
at scalar 10, producing two segments with the same RGB.

`physical-direct-underlines-plain.docx` has the same text, color, and
pagination, but omits both underlines. Only `word/document.xml` differs.
Run `python3 -B crates/rocx-layout/tests/fixtures/generate_direct_underlines.py`
with python-docx 1.2.0 to verify both packages; pass `--generate` to recreate
them.
