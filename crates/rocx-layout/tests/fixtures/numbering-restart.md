# Explicit never-restart list control (#49)

The deepest level declares `w:lvlRestart w:val="0"` in an otherwise
unchanged direct nine-level fixture. Its final components are 3, 4,
5 and 6 even after ancestors advance. An invalid branch that skips
its new depth-6 ancestor still rejects; a retained count is not an
active ancestor. Positive custom restart levels remain guarded.

Writer 25.8.7.3 printed a final component of 3 for all four deepest
items and grouped the outer counters across concrete IDs. This is
an application observation, not evidence for Word matching.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_numbering_restart.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-numbering-restart-*.docx
cargo test --locked -p rocx-layout --test numbering_restart
```
