# Explicit never-restart list control (#49)

The deepest level declares `w:lvlRestart w:val="0"` in an otherwise
unchanged direct nine-level fixture. Its final components are 3, 4,
5 and 6 even after ancestors advance. An invalid branch that skips
its new depth-6 ancestor still rejects; a retained count is not an
active ancestor. The custom control resets depth 8 when level 7
occurs, but not when the next shallower paragraph is at level 8
(both trigger levels here are one-based). The invalid control
requests resetting on the numbered level itself and rejects.

In Writer 25.8.7.3's PDF export, both controls printed `3` as the
last component at `Branch 9`, `Deep sibling`, `Deep restart` and
`Restart 9`. Writer also shared root counters across the two concrete
instances in this sample. The Rocx test asserts its distinct
instance and restart policy, not Writer or desktop Word fidelity.

Writer 25.8.7.3 printed a final component of 3 for all four deepest
items and grouped the outer counters across concrete IDs. This is
an application observation, not evidence for Word matching.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_numbering_restart.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-numbering-restart-*.docx
cargo test --locked -p rocx-layout --test numbering_restart
```
