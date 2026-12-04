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
opener rejects TIFF. A future browser paint path will need a supported
representation distinct from the original package media, which must be
preserved in exported previews.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_inline_tiff.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-inline-tiff*.docx
```

To repeat the Writer witness, use an isolated Writer profile and export
the baseline DOCX to PDF. Extract its only image with `pdfimages -png`;
compare the RGB bytes with a Pillow decode of `word/media/image1.tiff`.
The generator requires python-docx; only this comparison requires Pillow.
