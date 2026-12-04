# One-hop numbering-style alias controls (#49)

The five independent controls share the same nine-level decimal body.
The alias's abstract holds only `w:numStyleLink`; the corresponding
numbering style selects a separate owner instance with reciprocal
`w:styleLink` and nine explicit levels. The two body instances keep
distinct counters, even though both resolve to those levels. A tested
concrete start override changes only level 8 of the first instance.
On parent-level restart, this profile uses that instance's overridden
value again; the second instance is unaffected. Missing styles and
aliases without a reciprocal terminal definition reject.

Writer 25.8.7.3 rendered both direct and alias packages with `2.` on
`Branch 1`, `3.` on `Second root`, and `4.` on the final restarted
root. Rocx's independent concrete counters use `2.`, `2.`, and `3.`.
Writer honored the override on `Branch 9` (`…7.`) but printed `…3.`
for `Deep restart`; rocx uses `…7.` on that restart. These controls
therefore compare rocx hosts and preserve the authored structures, not
qualify Word numbering behavior. Desktop Word evidence remains open.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_numbering_alias.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-numbering-alias-*.docx
cargo test --locked -p rocx-layout --test deep_decimal_lists
```
