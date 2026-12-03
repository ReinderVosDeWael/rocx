# Standalone inline BMP (#55)

`physical-inline-bmp.docx` contains one embedded Windows `BITMAPINFOHEADER`
image in an otherwise empty body paragraph between `Before` and `After`.
The 17×16 source has four solid color quadrants, bottom-up BGR order, and
one byte of padding after each row. The picture's explicitly declared
extent is 40×34 pt; it is placed on its own physical sheet without text
hits. Switching from the corresponding PNG to BMP reuses body geometry.

Use the Rust/Python `open_sized_section_pages` or JavaScript
`openSizedSectionPages` opener. Read the exact embedded payload through
`image_bytes` or `imageBytes`; `image_png`/`imagePng` never returns BMP.
The Firefox renderer consumer checks the four colors near the bounds to
detect upside-down rows, incorrect stride, and unintended letterboxing.
The consumer results compare edit-preview bytes without replacing the
picture or changing its media.

The `-truncated` companion removes the final padding byte. The
`-wrong-mime` companion still contains the BMP but declares PNG. Neither
passes admission. Top-down, paletted, compressed, or non-40-byte-header
BMP variants are outside the guarded profile.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_inline_bmp.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-inline-bmp*.docx
```

Use `--generate` to regenerate the packages.
