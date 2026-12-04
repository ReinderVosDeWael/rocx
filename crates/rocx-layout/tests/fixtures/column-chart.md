# Standalone column chart controls (#56)

The fixture generator uses `python-docx` for the package and body, with a
handwritten DrawingML chart at a relationship-selected noncanonical path.
One literal series maps `East`, `West`, and `North` to `4`, `3`, and `8`.
The `negative` control changes `West` to `-3`, leaving the chart extent
unchanged. The `wider` control keeps the positive values but increases
the width from 180 to 240 pt. Height remains 96 pt in all cases.

Writer 25.8.7.3 exported all three names and placed the following solid
bar interiors. Coordinates are inclusive pixel bounds `(left, top,
right, bottom)` of the dominant non-neutral RGB `(79, 129, 189)`,
measured with `pdftoppm -scale-to 560 -singlefile` on the one-sheet PDFs.

| Control | East | West | North |
| --- | --- | --- | --- |
| Positive | `(91,147,131,200)` | `(195,160,236,200)` | `(300,92,341,200)` |
| Negative | `(91,134,131,179)` | `(195,180,236,214)` | `(300,88,341,179)` |
| Wider | `(105,147,161,200)` | `(248,160,304,200)` | `(391,92,447,200)` |

All three exports put `Before` and `After` at the same PDF text positions.
The negative case moves the zero baseline and extends the `West` bar
down; the wider case spreads categories without changing bar heights or
body advance. These are Writer observations, not prescribed axis
scaling, theme colors, or a desktop Word match.

The sized section opener uses the exact declared extent. It lays out
one unadorned clustered series with 1–8 short ASCII category labels
and signed values in hundredths from −1000 to 1000. It shapes the
labels with the session face at 9 pt, chooses bounded ticks in
hundredths on a 1/2/5 ladder and plots positive and negative values on opposite
sides of zero. The `fractional` control uses `3.25`; the `zero`
control has a label but no bar. A clipped, read-only chart layer
does not create body hits or editing offsets. Oversized/tiny plot
constraints, mismatched axis IDs, and values finer than hundredths
fail closed. Workbooks and custom chart formatting remain unsupported.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_column_chart.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-column-chart-*.docx
cargo test --locked -p rocx-layout --test column_chart
```
