# Direct picture crop controls (#55)

`physical-inline-crop.docx` uses the same 17×16 four-quadrant BMP and
40×34 pt drawing extent as the uncropped BMP control. Its
`a:srcRect l="50000" t="50000"` hides the left and top halves. The
lower-right purple quadrant should fill the declared extent. The `-empty`
package also crops the right half, leaving no visible width. It changes
only the main part, and must remain rejected.

Writer 25.8.7.3 exported the cropped DOCX to PDF. Poppler's 144 dpi
raster contained 5,440 pixels exactly equal to the lower-right color
and none equal to the other three quadrant colors. This is an import
witness, not desktop Word placement or pagination evidence.

The rocx sized sectioned opener still rejects both source rectangles.
To qualify direct crop placement, keep the original image bytes and
extent, keep the decoration outside body hits, and compare decoded pixels
near each new bound in both painters. Negative margins, empty crops,
transforms and floating placement are outside the initial crop profile.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_inline_crop.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-inline-crop*.docx
```
