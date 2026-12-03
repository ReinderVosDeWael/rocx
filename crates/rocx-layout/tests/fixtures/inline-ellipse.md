# Standalone inline ellipse fixture (#56)

`physical-inline-ellipse.docx` is an independent python-docx package with
handwritten DrawingML. It puts a single solid green locked-canvas ellipse
between two ordinary paragraphs, without text, an outline, a relationship, or
media. Its `wp:extent`, group extent, group child extent and shape extent
are all 508000 × 304800 EMU (40 × 24 pt). The group and shape origins
are zero and the declared sRGB fill is `209050`. The `lock` prefix is
deliberately different from the authoring compiler's `lc` prefix.

The sized sectioned opener measures the intrinsic box (2560 × 1536 in
1/64 pt) and reserves its original body slot without rows or source
targets. The separate ellipse layer yields its page-local bounds and fill.
The unit test also checks the raw shape of the public `ShapeRun` declaration.

The companion packages isolate layout boundaries and paint:

| Companion | Height (EMU) | Rounded layout units | Fill |
| --- | ---: | ---: | --- |
| `-fit` | 305,197 | 1,538 | `209050` |
| `-spill` | 305,395 | 1,539 | `209050` |
| `-recolor` | 305,197 | 1,538 | `B04070` |

Their 1,160-twip page height and 200-twip top and bottom margins leave a
2,432-unit body extent. With the pinned 12 pt font's 894-unit body row,
`-fit` gives the atomic drawing the exact remaining 1,538 units.
`-spill` increases only the four matching extent heights, by one rounded
unit and moves the whole ellipse to the next sheet. `-recolor` changes
only the solid fill and retains both body pages. Native, installed Python
and Wasm compare ellipse geometry, text-hit absence and exact neighboring
preview bytes. The browser renderer checks center color and a white corner.
These are not measured Word or Writer placements; the Writer
`mc:AlternateContent` control remains rejected.

Regenerate or verify with python-docx 1.2.0:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_inline_ellipse.py
python3 -B tools/validate_ooxml.py --schema-dir "$ROCX_SCHEMA_DIR" \
  crates/rocx-layout/tests/fixtures/physical-inline-ellipse*.docx
```

Add `--generate` to the first command to rewrite the fixture.
