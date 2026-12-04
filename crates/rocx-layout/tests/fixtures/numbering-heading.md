# Implicit multilevel depth and heading association (#49)

These controls remove `w:multiLevelType` from an explicit contiguous
nine-level list. One also links the first level to the existing
`Heading1` paragraph style; its body paragraphs remain Normal and
carry direct `numPr`. The association does not apply heading styles
to those body paragraphs, change their page positions, or add
heading text. A missing associated style still rejects.

This isolates metadata present in the exact numId 60 catalog
projection without admitting heading-inherited numbering or
the catalog's styled label geometry.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_numbering_heading.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-numbering-heading-*.docx
cargo test --locked -p rocx-layout --test numbering_heading
```
