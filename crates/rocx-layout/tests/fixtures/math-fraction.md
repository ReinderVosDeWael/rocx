# Direct Office Math fraction controls (#56)

The standalone equation is one direct `m:oMath` with `m:f`, an unformatted
`12` numerator and `345` denominator. The linear control adds
`m:fPr/m:type="lin"`; the mixed control places the stacked equation
after ordinary text in the same paragraph. The literal control uses
ordinary `12/345` text. `Before` and `After` bracket each case. `spill`
uses a shorter sheet to exercise atomic pagination. `small` requests
active `m:smallFrac` through the settings part and is rejected.

Writer 25.8.7.3 exported the standalone operands at the following PDF
text boxes (points, measured with `pdftotext -bbox`):

| Case | Extracted text | x range | y range |
| --- | --- | --- | --- |
| Stacked numerator | `12` | 14.350–26.376 | 24.726–38.019 |
| Stacked denominator | `345` | 11.250–29.277 | 39.773–53.066 |
| Linear | `12/345` | 10.000–45.250 | 25.359–38.643 |
| Literal | `12/345` | 10.100–45.068 | 24.677–39.317 |

The mixed form splits the operands vertically like the standalone form;
both put the next paragraph 13.800 pt below the linear or literal
control. These bounds are one Writer font and export configuration,
not desktop Word evidence or a prescribed layout algorithm. They do
not measure the fraction bar, baseline, or visible pixel extents.

The sized section opener paints only the standalone stacked fraction,
using the caller's static TrueType MATH font. The test font is the
checked-in DejaVu Sans subset; the geometry is not a match claim against
Writer's or Word's font. Linear and mixed forms stay guarded, and the
literal control remains editable text. No fraction operand becomes a
body caret stop.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_math_fraction.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-math-fraction-*.docx
cargo test --locked -p rocx-layout --test math_fraction
```
