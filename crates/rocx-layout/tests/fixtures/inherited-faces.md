# Inherited face fixtures (#172)

Independent python-docx packages use the guarded base: one 1600 × 1250
twip section, 200-twip margins, no gutter, and Normal at 12 pt. The only
document default is the Latin font `Layout Primary`. Synthetic family names
are caller catalog keys, not installed font dependencies. Every `w:rFonts`
specifies exactly equal `w:ascii` and `w:hAnsi`.

| Body paragraph | Text | Original effective face | Alternate effective face |
| --- | --- | --- | --- |
| 0 | `Shared word` | Primary (docDefaults) | Primary (docDefaults) |
| 1 | `Shared word` | Alternate (Leaf based on Base) | Primary (Leaf based on Base) |
| 2 | `Shared word` | Alternate (direct) | Alternate (direct) |
| 3 | empty | Alternate (Leaf based on Base) | Primary (Leaf based on Base) |

Leaf adds no properties; Base supplies the inherited face. The Base `rFonts`
declaration in `word/styles.xml` is the only package payload difference.
Repeated text probes face-aware cache keys; the empty paragraph probes inherited
metrics. No particular wrapping or pagination is assumed.

The sectioned pair (`physical-sectioned-faces*.docx`, #45) inserts an empty
boundary paragraph at body index 1 (primary face), before the same inherited
and direct cases. The new section is 2160 × 1600 twips with unchanged margins.
Only the Base face differs between these two packages; body content and both
section properties are identical.

Regenerate with `--generate`; check typed python-docx and raw XML readback,
payload difference, and deterministic regeneration with:

```sh
/repositories/rocx/.venv/bin/python -B crates/rocx-layout/tests/fixtures/generate_inherited_faces.py
/repositories/rocx/.venv/bin/python -B tools/validate_ooxml.py --schema-dir /tmp/rocx-validation-schemas \
  crates/rocx-layout/tests/fixtures/physical-inherited-faces.docx \
  crates/rocx-layout/tests/fixtures/physical-inherited-faces-alt.docx \
  crates/rocx-layout/tests/fixtures/physical-sectioned-faces.docx \
  crates/rocx-layout/tests/fixtures/physical-sectioned-faces-alt.docx
```
