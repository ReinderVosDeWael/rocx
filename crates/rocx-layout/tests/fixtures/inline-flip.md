# Axis-only inline picture flips (#55)

The `physical-inline-flip-*` fixtures embed the same four-color BMP as
the uncropped control. Their 40×34 pt drawing extent is unchanged.
The horizontal and vertical cases set the corresponding `a:xfrm` switch.
The off case explicitly sets both switches to false. The `-with-crop`
case combines an active flip and a direct crop and remains rejected.

Writer 25.8.7.3's PDF raster at 144 dpi puts the source quadrants
in these orders, reading top-left, top-right, bottom-left, bottom-right:

| Case | Source quadrant indices, counted from zero |
| --- | --- |
| horizontal | 1, 0, 3, 2 |
| vertical | 2, 3, 0, 1 |
| off | 0, 1, 2, 3 |

`page_images` (Rust), `page_images_json` (Python), and `pageImages`
(JavaScript) expose the optional authored `flip_horizontal` and
`flip_vertical` flags. The flips change only ink. No text hits appear
inside the extent and preview export retains the original media.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_inline_flip.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-inline-flip-*.docx
```
