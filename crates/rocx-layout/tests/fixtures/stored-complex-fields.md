# Guarded stored complex fields (Forgejo #52)

The first paragraph is `See `, one direct complex field, and ` now`. The
field has separate begin, instruction, separator and end runs. Between the
separator and end, two runs store `Alpha Delta`. The cache spans `[4, 15)`
and wraps into two selectable fragments. The entire paragraph is read-only;
the second paragraph, `After`, can be edited without changing the field.

The clean fixtures differ only in the inert instruction (`DATE` or `TIME`).
The rejected fixture differs from the first clean fixture only in `w:dirty`.
Run `python3 -B crates/rocx-layout/tests/fixtures/generate_stored_complex_fields.py`
with python-docx 1.2.0 to verify the fixtures; pass `--generate` to recreate them.
