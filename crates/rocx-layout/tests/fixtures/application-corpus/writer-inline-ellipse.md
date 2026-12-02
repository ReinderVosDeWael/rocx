# LibreOffice Writer standalone inline ellipse (#56)

The `.docx` is an unmodified export from LibreOffice Writer 25.8.7.3
580(Build:3) on Linux x86-64, using `Office Open XML Text` from the matching
`.fodt`. The source is original fixture content under the
[repository license](../../../../../LICENSE). It places a textless green
40 × 24 pt ellipse anchored as a character between two plain paragraphs.
Neither package contains an embedded image of the ellipse.

| File | SHA-256 |
| --- | --- |
| `writer-inline-ellipse.fodt` | `a02fca718c6d51e173e61e8e98a87a9be5adc48c8dcff1c435a7e8a46d57f9a9` |
| `writer-inline-ellipse.docx` | `ede18b1f73cd77e6322244c90407abf8e4d0fe62ec2aacf6ffed11e3808bf3d5` |

From the repository root, run with python-docx 1.2.0, the same Writer version,
Poppler (`pdftotext` and `pdftoppm`, tested on 25.03.0), and DejaVu Sans
installed:

```sh
python3 -B crates/rocx-layout/tests/fixtures/application-corpus/check_writer_inline_ellipse.py
python3 -B tools/validate_ooxml.py --schema-dir "$ROCX_SCHEMA_DIR" \
  crates/rocx-layout/tests/fixtures/application-corpus/writer-inline-ellipse.docx
CARGO_BUILD_JOBS=2 CARGO_PROFILE_TEST_DEBUG=0 \
  cargo +1.88 test --locked -p rocx-layout --test writer_inline_ellipse --test inline_ellipse
```

The verifier checks all ten ZIP payloads against a fresh Writer export
(not container timestamps), checks body paragraphs with python-docx, and
inspects the drawing via XML. It then reopens the retained **DOCX** in
Writer, exports to PDF, and checks the raster and PDF word boxes. The
single-page result has 11,947 exact `#209050` pixels at 288 dpi, with
half-open bounds `[284, 443) × [340, 435)`. That is roughly 40 × 24 pt,
left-aligned with the text, between the two neighboring text lines. The
ink coverage and blank bounding-box corner distinguish it from a solid
rectangle. Transitional schema and OPC validation passed for the DOCX.

## Native admission boundary

The unchanged sectioned opener fails with
`body block 1: run 0: unsupported {http://schemas.openxmlformats.org/markup-compatibility/2006}AlternateContent`.
The original has `mc:Choice Requires="wps"` with one `wp:inline`, plus a
VML `v:oval` fallback. The WPS shape is not the locked canvas covered by
the [old measurement fixture](../inline-ellipse.md). It has an explicit
zero-width no-fill outline, and `wp:extent` is 508000 × 304800 EMU while the
shape transform has 507960 × 304920 EMU. Even after conversion to 1/64 pt,
the outer and transform heights differ (1536 and 1537). Neither dropping
the compatibility wrapper nor reusing the locked-canvas equality test
is a qualified geometry policy for this input.

This is viewer evidence, not rocx rendering or admission. Supporting the
fixture needs guarded choice/typed-source agreement, a policy for authored
extent discrepancies, and an atomic non-text placement and separate shape
paint path qualified across native, installed Python, Wasm, and Firefox.
