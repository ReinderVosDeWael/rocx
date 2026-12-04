# Nested body field caches (#52)

The fixture body contains a clean locked `TITLE` field wrapping a
clean locked simple `DATE` result. The stored display is `A 1999 Z`,
with `1999` painted direct RGB `2050B0`. The literal control uses
ordinary runs with the same text and color. The metadata title and
current date are not the field result.

Only one nested simple-field level is admitted in this body profile.
Both outer and nested instructions must be supported, explicitly
locked and clean, with nonempty saved text. The inner run color
changes paint, not geometry or selection. The containing paragraph is
read-only. Neighbor previews preserve both field instructions and
the complete cache. The `dirty`, `unlocked`, `deep`, `toc` and `raw`
controls verify the boundaries. No instruction is evaluated.

The `physical-nested-complex-cache-*` controls use standalone begin,
instruction, separator and end runs around both levels. The clean
cached display `A 1987 Z` uses `C02030` for `1987`. The literal
control matches the geometry and paint; dirty, unlocked, and missing
end markers reject. The missing-end case deliberately fails structural
validation. The markers and instruction text create no glyphs or carets.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_nested_cache.py
python3 -B crates/rocx-layout/tests/fixtures/generate_nested_complex_cache.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-nested-cache-*.docx
cargo test --locked -p rocx-layout --test nested_cache
cargo test --locked -p rocx-layout --test nested_complex_cache
```
