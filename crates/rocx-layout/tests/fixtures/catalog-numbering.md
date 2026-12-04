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
  overrides. [Separate controls](multilevel-overrides.md) qualify
  the slots and zero start in isolation. Implicit multilevel type,
  heading associations, non-tab suffixes, alignment and styled
  labels remain outside that profile.
- `deep-wide` preserves the exact numbering part but widens the
  synthetic harness's left margin from 10 to 20 pt. At 12 pt the
  pinned face's right-aligned label can cross the narrower page
  edge. `deep-wide-unstyled` differs from `deep-wide` only by
  removing the root abstract's bold declaration and the concrete
  root replacement's italic declaration. The unstyled control
  admits all nine body items, with `g)`, `(4)` and `0.` at levels
  0, 1 and 8. With the pinned Book/Oblique pair, the styled control
  renders the same counter values. Only the concrete root's effective
  italic label uses slot 1; the superseded abstract bold declaration
  does not require a supplied Bold face. The original narrower
  projection still rejects off-page ink.
- `replacement` retains numId 9049 and its exact style-owned
  parenthesized lower-Roman replacement with a concrete start of 6.
  Writer 25.8.7.3 paints `(vi)` at 10.1 pt and starts body text at
  46.1 pt. `replacement-ascii` replaces one uncovered emoji with
  `[note]`, leaving numbering, styles and `numPr` unchanged. Rocx
  admits this variant and preserves the original missing-glyph guard.

## Writer observations for the deep projection

Writer 25.8.7.3 printed `7)` at x=21.60–31.38 pt and the first body
word at x=34.10 pt; its continuation began at x=46.10 pt. The next
label and body word touched as `(4)Numbered` at x=10.10 pt. Levels
2 and 4 put right-aligned label ink left of the margin
(x=1.00–10.07 pt) and the body at x=46.10 pt; levels 3 and 5–8
put labels at the margin and the body at x=46.10 pt. Writer printed
`1.` at level 8 despite the authored zero start. These observations
describe this projection and do not establish Word equivalence or
override the engine's tested counter policy.

For a disposable output directory `scratch`, generate and compare
the projections with:

```sh
python3 -B examples/all_features.py "$scratch/catalog.docx"
python3 -B crates/rocx-layout/tests/fixtures/project_catalog_numbering.py \
  "$scratch/catalog.docx" "$scratch/catalog.run-text.docx" "$scratch"
python3 -B tools/validate_ooxml.py "$scratch"/physical-catalog-numbering-*.docx
cargo test --locked -p rocx-layout --test catalog_numbering
```
