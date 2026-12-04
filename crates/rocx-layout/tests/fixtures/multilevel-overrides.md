# Concrete override slots through level nine (#49)

Two independent files apply the same three overrides to numId 7:
start level 0 at 7, replace level 1 with a lower-Roman counter
starting at 4, and start level 8 at 0. Their only difference is the
order of those override slots. NumId 8 retains the shared abstract
unchanged. A duplicate slot rejects, even when each individual entry
is structurally valid.
Writer 25.8.7.3 printed identical selected labels for both orders.
It honored `7.` and `iv.` but printed `…3.` instead of `…0.`
at depth eight, and shared outer counters between the two IDs.
This is not Word-fidelity evidence.

These are deliberately simpler than the authored catalog numId 60
projection. That projection also uses implicit multilevel metadata,
non-tab suffixes, heading associations, alignment and styled label
runs. Those must be qualified without modifying the catalog.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_multilevel_overrides.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-multilevel-overrides-*.docx
cargo test --locked -p rocx-layout --test multilevel_overrides
```
