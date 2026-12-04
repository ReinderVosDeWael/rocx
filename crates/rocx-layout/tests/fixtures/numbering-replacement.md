# Concrete single-level numbering replacement controls (#49)

These specimens use two concrete IDs with one shared single-level
decimal abstract. A replacement on instance 1 changes it to
lower-Roman labels, with the same geometry and no change to instance
2. The replacement level starts at 4; the `start` variant also
declares a concrete `startOverride` of 6. The mismatch specimen
puts a level-1 definition in a level-0 override slot.

Writer 25.8.7.3 renders the replacement and honors the explicit
override start, but shares the counter between concrete IDs. In the
`start` variant it prints `vi.`, `vii.`, `8.`, `ix.`, `10.`. The
rocx profile keeps separate counters, expecting `vi.`, `vii.`,
`1.`, `viii.`, `2.`. This is not desktop Word qualification.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_numbering_replacement.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-numbering-level-replacement-*.docx
cargo test --locked -p rocx-layout --test numbering_replacement
```
