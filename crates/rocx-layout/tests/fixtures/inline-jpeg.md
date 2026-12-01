# Physical inline JPEG fixture (#55)

`physical-inline-jpeg.docx` is generated independently with `python-docx`
and Pillow. The 16 × 16 RGB JPEG uses sequential encoding and no orientation
metadata. The package has a direct `wp:inline` picture with an internal
relationship and a declared `image/jpeg` content type. Its 40 × 34 pt extent
does not match the square intrinsic appearance; the image stretches to the
declared dimensions at `(640, 640)` in 1/64 pt on the middle of three sheets.

The malformed controls change only one payload: `-wrong-mime` says
`image/png` in `[Content_Types].xml`, and `-truncated` cuts the JPEG at the
scan header while retaining its valid frame header. Neither publishes
geometry. The native/Wasm and installed-Python oracles compare placements,
media bytes, rejections, and the full edited DOCX; independent ZIP readback
checks that a neighboring text edit changes only `word/document.xml`.

Regenerate or verify from the checkout using Python with `python-docx==1.2.0`
and `Pillow==11.3.0` installed (omit `--generate` for verification):

```sh
python crates/rocx-layout/tests/fixtures/generate_inline_jpeg.py --generate
```
