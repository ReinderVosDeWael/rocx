# Numbering projections from the authored catalog (#49)

`project_catalog_numbering.py` takes the generated all-features source
and its `run-text` resource-edit variant. It copies their entire
`word/numbering.xml` bytes, relevant style declarations, and selected
paragraphs' direct `numPr` into an otherwise independent plain body.
It retains visible paragraph text but removes unrelated run and
paragraph formatting. This separates numbering admission from the
full-document gates in #57.

- `bullets` exercises the exact catalog owner instance 61, shared
  instance 62, and style alias 63. They have no explicit level indents
  or tabs. Writer 25.8.7.3 shows the bullet at about 10.1 pt and the
  initial text at about 46.1 pt, with wrapped text returning to
  10.1 pt. The rocx profile uses the default tab on the first row only.
  `bullets-tab-480` changes only the tab setting to 480 twips.
- `deep` retains numId 60's nine actual levels and three concrete
  overrides. Multiple overrides, implicit multilevel type, heading
  associations, suffixes, label formatting and zero starts are not
  covered by the guarded decimal/mixed controls.
- `replacement` retains numId 9049 and its exact style-owned
  parenthesized lower-Roman replacement with a concrete start of 6.
  Writer 25.8.7.3 paints `(vi)` at 10.1 pt and starts body text at
  46.1 pt. `replacement-ascii` replaces one uncovered emoji with
  `[note]`, leaving numbering, styles and `numPr` unchanged. Rocx
  admits this variant and preserves the original missing-glyph guard.

For a disposable output directory `scratch`, generate and compare
the projections with:

```sh
python3 -B examples/all_features.py "$scratch/catalog.docx"
python3 -B crates/rocx-layout/tests/fixtures/project_catalog_numbering.py \
  "$scratch/catalog.docx" "$scratch/catalog.run-text.docx" "$scratch"
python3 -B tools/validate_ooxml.py "$scratch"/physical-catalog-numbering-*.docx
cargo test --locked -p rocx-layout --test catalog_numbering
```
