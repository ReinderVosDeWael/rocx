# Guarded stored simple fields (#141)

The first paragraph is `See `, one direct `w:fldSimple`, and ` now`.
The field stores plain text `Alpha Delta` in `[4, 15)`. Its instruction
is `DATE` in the original, `TIME` in the alternate, and `TITLE` in the
metadata variant. Only the instruction differs; the live title is not
`Alpha Delta`. The layout renders just the stored text, wraps it into two visible
segments, and refuses preview edits anywhere in that paragraph.
The second paragraph, `After`, remains an ordinary edit target.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_stored_simple_fields.py`
with python-docx 1.2.0 to verify the fixtures; pass `--generate` to
recreate them.
