# Generated numbering separators (#49)

The three fixtures differ only in `w:suff`: tab, space, or nothing.
They use the same unformatted level-0 decimal label and independent
concrete counters. The label stays at the left margin. The first source
glyph starts at the default tab, after a pinned-font space advance,
or directly after the label advance. The continuation rows remain at
the margin. No suffix adds a source character or caret stop.

At 12 pt the pinned test face adds 244 layout units for the space;
only the tab variant places the first body caret at 46 pt. This
profile does not qualify the catalog's nested aligned and styled
numbering combination.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_list_suffixes.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-list-suffix-*.docx
cargo test --locked -p rocx-layout --test list_suffixes
```
