# Inline picture rotation controls (#55)

The Writer controls embed exactly the same four-color BMP. Four have a
40 × 40 pt drawing and differ only in the direct `a:xfrm/@rot` attribute.
The diagonal witness sets 45°. The non-square witness sets 90° on a
40 × 34 pt drawing.

Writer 25.8.7.3 paints the square controls on sheet two. At 144 dpi the
exact source colors appear in this order (top-left, top-right, bottom-left,
bottom-right):

| Degrees | Source quadrants | Exact-color raster bounds (right/bottom exclusive) |
| --- | --- | --- |
| 0 | 0, 1, 2, 3 | `(38, 20, 118, 100)` |
| 90 | 2, 0, 3, 1 | `(38, 19, 119, 100)` |
| 180 | 3, 2, 1, 0 | `(38, 19, 119, 100)` |
| 270 | 1, 3, 0, 2 | `(38, 19, 119, 100)` |

The small bounds difference is an observation, not a normative layout
rule. The exact-color method is not used to qualify the diagonal or
non-square cases. These are Writer observations, not desktop Word parity.
The layout profile exposes `rotation_degrees` through existing image
placement accessors. Arbitrary angles, non-square active rotation,
and active rotations combined with crop or flip reject explicitly.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_inline_rotation.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-inline-rotation-*.docx
python3 -B crates/rocx-layout/tests/fixtures/observe_inline_rotation.py
```
