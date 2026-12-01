# Direct hyperlink fixtures (#131)

`physical-direct-hyperlink.docx` and `physical-direct-hyperlink-alternate.docx`
are independent python-docx fixtures, not rocx output. Both use the guarded
keep-with-next base: a 1600 × 1250 twip page, 200-twip margins, no gutter,
no `w:docDefaults`, and Normal with a 12 pt size and no other run properties.

| Body slot | Scalar range | Text (spaces significant) | XML |
| --- | --- | --- | --- |
| 0 | `[0, 4)` | `See ` | Plain direct run |
| 0 | `[4, 15)` | `Alpha Delta` | One plain direct run in a direct `w:hyperlink` |
| 0 | `[15, 19)` | ` now` | Plain direct run |
| 1 | `[0, 5)` | `After` | Plain direct run |

At the 1200-twip body width with the pinned DejaVu Sans subset, the natural
wrap at scalar offset 10 splits the link into `[4, 10)` and `[10, 15)`.
There are no explicit line breaks or hyperlink run properties.

`w:hyperlink/@r:id` is `rId9` in both main document parts. It selects the
external hyperlink relationship in `word/_rels/document.xml.rels`. Its `Target`
is `https://example.invalid/original` in the first fixture and
`https://example.invalid/alternate` in the second. This attribute value is
the only package payload difference. Verification never fetches either URL.

Verify byte-for-byte regeneration, python-docx readback, exact XML run
structure, and the target-only difference with python-docx 1.2.0:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_direct_hyperlinks.py
```

Add `--generate` to rewrite the fixtures. Validate both packages with the
repository's cached ECMA-376 schemas:

```sh
python3 -B tools/validate_ooxml.py --schema-dir "$ROCX_SCHEMA_DIR" \
  crates/rocx-layout/tests/fixtures/physical-direct-hyperlink.docx \
  crates/rocx-layout/tests/fixtures/physical-direct-hyperlink-alternate.docx
```
