# Standalone inline ellipse fixture (#56)

`physical-inline-ellipse.docx` is an independent python-docx package with
handwritten DrawingML. It puts a single solid green locked-canvas ellipse
between two ordinary paragraphs, without text, an outline, a relationship, or
media. Its `wp:extent`, group extent, group child extent and shape extent
are all 508000 × 304800 EMU (40 × 24 pt). The group and shape origins
are zero and the declared sRGB fill is `209050`. The `lock` prefix is
deliberately different from the authoring compiler's `lc` prefix.

The bridge recognizes and measures the intrinsic box (2560 × 1536 in 1/64
pt), but the layout open must still fail at body block 1. No rows, paint,
or source targets can be obtained for the ellipse. The unit test also
checks raw admission against the public `ShapeRun` authoring declaration.

Regenerate or verify with python-docx 1.2.0:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_inline_ellipse.py
python3 -B tools/validate_ooxml.py --schema-dir "$ROCX_SCHEMA_DIR" \
  crates/rocx-layout/tests/fixtures/physical-inline-ellipse.docx
```

Add `--generate` to the first command to rewrite the fixture.
