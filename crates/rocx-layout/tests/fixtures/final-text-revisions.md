# Final-text revisions (#143)

The first paragraph has a plain `See ` prefix, one direct deletion,
one direct insertion containing `Alpha Delta`, and a plain ` now`
suffix. The final view exposes exactly `See Alpha Delta now`. Its
selection offsets do not include the hidden deletion. The original
and alternate differ only in author metadata and deleted text.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_final_text_revisions.py`
with python-docx 1.2.0 to verify both; pass `--generate` to recreate
them.
