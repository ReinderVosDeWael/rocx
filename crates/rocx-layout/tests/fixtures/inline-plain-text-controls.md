# Inline plain-text controls (#145)

The first paragraph contains `See `, an unbound inline `w:sdt`
with explicit plain-text type and stored text `Alpha Delta`, then
` now`. The alternate changes only the control tag. The stored text
selects across two rows, but the paragraph has no layout preview
edits. The following `After` paragraph is an ordinary edit target.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_inline_plain_text_controls.py`
with python-docx 1.2.0 to verify both packages; pass `--generate` to
recreate them.
