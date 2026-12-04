# Baseline RGB TIFF controls (#55)

`physical-inline-tiff.docx` contains one embedded 17×16 little-endian
classic TIFF in an otherwise empty paragraph. The baseline image has a
single uncompressed, contiguous RGB strip, 8 bits per channel, top-left
orientation, and the same four colors and 40×34 pt drawing extent as the
BMP control. `-truncated` drops the last strip byte; `-wrong-mime` only
changes the package MIME declaration to PNG.

Writer 25.8.7.3 imported the baseline DOCX. The PDF's extracted 17×16
image matched all 272 decoded TIFF pixels. This is a decode witness, not
desktop Word or matching pagination evidence. The sized sectioned rocx
opener preserves the TIFF media but paints a derived BMP. Inspect the two
with `image_bytes` / `image_paint` (Rust and Python) or
`imageBytes` / `imagePaint` (JavaScript). The misplaced MIME and truncated
strip fail admission. An edit to `After` preserves all package parts
except the main story. The painted picture provides no body text hits.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_inline_tiff.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-inline-tiff*.docx
```

To repeat the Writer witness, use an isolated Writer profile and export
the baseline DOCX to PDF. Extract its only image with `pdfimages -png`;
compare the RGB bytes with a Pillow decode of `word/media/image1.tiff`.
The generator requires python-docx; only this comparison requires Pillow.
