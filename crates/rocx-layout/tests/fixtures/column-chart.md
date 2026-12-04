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

The editor reads the literal data through the selected chart relationship.
The layout opener still rejects all three drawings. A guarded plot must
preserve the declared extent, shape its labels with a pinned font, and
qualify the plot rectangle, ticks, baseline, clipping and paint order
without exposing chart labels as body hits or editing offsets.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_column_chart.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-column-chart-*.docx
cargo test --locked -p rocx-layout --test column_chart
```
