# Nested default gutters (#49)

These nine-level controls mix existing explicit indents with
default-indent center, right and logical-end labels. One concrete
instance replaces its centered child and tab with a logical-start
legal `(4)` and no separator. This keeps other instances' labels
and first-row positions unchanged. The right and end labels align
at the same anchor but use a tab and measured space respectively.

Only `word/numbering.xml` differs. The renderer keeps suffix and
label out of source hits. Authored indent-only levels and styled
labels in the exact catalog projection still need qualification.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_nested_list_gutters.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-nested-list-gutters-*.docx
cargo test --locked -p rocx-layout --test nested_list_gutters
```
