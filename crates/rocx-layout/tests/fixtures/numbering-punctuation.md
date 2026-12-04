# Bounded numbering punctuation (#49)

The nine-level control renders the first lower-letter label as `b)`
and the legal uppercase Roman child as `(4)`. A cumulative
grandchild uses `b.IV.1.`, retaining the stored ancestor formats
without inheriting their punctuation or legal display.

The rejection control differs only in its level-1 template:
`(%1)` references an ancestor and lies outside the qualified
current-level parentheses grammar. Both files retain the original
body, styles, explicit tab stops and pagination settings.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_numbering_punctuation.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-numbering-punctuation-*.docx
cargo test --locked -p rocx-layout --test numbering_punctuation
```
