# Physical inline PNG fixtures (#133)

`physical-inline-png.docx` and `physical-inline-png-alternate.docx` are
independent python-docx fixtures, not rocx output. Both use the guarded
keep-with-next base: a 1600 × 1250 twip page, 200-twip margins, no gutter,
no `w:docDefaults`, and 12 pt Normal body text. Neither has header or
footer stories.

| Body slot | Contents |
| --- | --- |
| 0 | Plain `Before` run |
| 1 | One run containing only `w:drawing/wp:inline` |
| 2 | Plain `After` run |

The declared `wp:extent` and picture transform extent are 508000 × 431800
EMU (40 × 34 pt). The printable body is 60 × 42.5 pt. The PNG fits on a
fresh sheet, but leaves only 8.5 pt of vertical room, less than one
12 pt row using the pinned font. Thus the expected flow puts `Before`
on sheet 0, the PNG on sheet 1, and `After` on sheet 2.

The picture's `a:blip/@r:embed` selects the internal image relationship in
`word/_rels/document.xml.rels` targeting `media/image1.png`. The content
type is `image/png`. The alternate reverses the two rows of the 2 × 2
RGBA bitmap; `word/media/image1.png` is the only changed ZIP payload.

Verify reproducible bytes, python-docx readback, and raw XML/OPC structure
with python-docx 1.2.0:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_inline_png.py
```

Add `--generate` to rewrite both fixtures. Validate both independently
with the repository's cached ECMA-376 schemas:

```sh
python3 -B tools/validate_ooxml.py --schema-dir "$ROCX_SCHEMA_DIR" \
  crates/rocx-layout/tests/fixtures/physical-inline-png.docx \
  crates/rocx-layout/tests/fixtures/physical-inline-png-alternate.docx
```
