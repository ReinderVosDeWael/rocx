# Guarded stored simple fields (#141)

The first paragraph is `See `, one direct `w:fldSimple`, and ` now`.
The field stores plain text `Alpha Delta` in `[4, 15)`. Its instruction
is `DATE` in the original, `TIME` in the alternate, and `TITLE` in the
metadata variant. Only the instruction differs; the live title is not
`Alpha Delta`. The layout renders just the stored text, wraps it into two visible
segments, and refuses preview edits anywhere in that paragraph.
The second paragraph, `After`, remains an ordinary edit target.

The `-locked-page` and `-locked-numpages` companions store the same
deliberately nonnumeric text with an explicit `w:fldLock="1"`. Changing
the instruction or lock does not change layout; a preview in `After`
preserves the saved text and the lock. Removing the lock is the only
change in `-unlocked-page`, which is rejected even though its cache is
clean. Rust, installed Python and Wasm exercise the ordinary sized
sectioned opener; none computes page fields.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_stored_simple_fields.py`
with python-docx 1.2.0 to verify the fixtures; pass `--generate` to
recreate them.
