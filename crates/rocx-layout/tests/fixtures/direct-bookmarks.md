# Direct bookmark fixtures (#51)

`physical-direct-bookmark.docx` wraps `A😀 Alpha Delta now` across sheets.
The pair `Destination` (ID 7) covers `Alpha Delta`, scalars `[3, 14)` in
body paragraph 0. The emoji tests scalar rather than byte or UTF-16 offsets.
Body paragraph 1 (`After`) is an independent layout edit target.

`physical-direct-bookmark-plain.docx` removes both markers but retains the same
run boundaries and geometry. `physical-direct-bookmark-unmatched.docx` removes
only the end marker; it must not produce a layout snapshot. The latter is a
negative fixture, not an example of supported markup. All three pass OOXML
schema and OPC relationship validation; the schema does not check pairing.

Verify or regenerate with `python-docx` 1.2.0:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_direct_bookmarks.py
python3 -B crates/rocx-layout/tests/fixtures/generate_direct_bookmarks.py --generate
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-direct-bookmark*.docx
```
