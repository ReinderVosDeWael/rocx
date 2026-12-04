# Labeled shapes and formatted text box controls (#56)

Two direct body drawings use a 72 × 44 pt locked canvas: a filled,
outlined rectangle labeled `Rect` and an otherwise equivalent ellipse
labeled `Oval`. Both have authored 10 pt centered blue text. The text
box controls carry two left-aligned 10 pt blue paragraphs with vertical
centering. One is inline, the other is page-relative at (112, 28) pt,
with `wrapNone`, no `layoutInCell`, and no effect extent.

Writer 25.8.7.3 exported the rectangle and ellipse labels near
`y=40.58–52.78 pt`; `After` started at `y=68.73 pt` in both. Writer
did not draw the text of either top-level `a:txSp` text box in this
encoding and put `After` at `y=39.33 pt`. The latter is an observation
of differing application support, not a qualified match or a reason
to discard authored text. Desktop Word evidence for this encoding
remains outstanding.

Native package inspection recovers the graphics and their text
without inserting anything into body offsets. The sized section
opener admits the rectangle and ellipse as atomic boxes. It uses
the pinned static TrueType face at the authored size, centers the
measured label, and clips paint to the box. A label too wide or tall
for the interior rejects instead of wrapping or shrinking. Standalone
inline boxes use vertically centered left-aligned lines. Both
`textbox-wide` and `textbox-mixed` are 84 × 44 pt. The mixed control
changes the second line to 11 pt red without moving neighboring body
text. The 72 pt-wide original and the 18 pt-high `textbox-tiny`
controls reject rather than wrapping or clipping away a line.
The equivalent 84 × 44 pt floating controls use the declared
(112, 28) pt page position. The nominal and shorter sheets put the
anchor on sheets one and two respectively, matching controls with
empty anchor paragraphs. A preceding text edit moves the box with
its anchor but retains the page-relative coordinates and source
markup. Square wrapping, behind-body paint and a box extending
beyond the sheet reject.

The separate [Writer-authored WPS witness](application-corpus/writer-text-boxes.fodt)
does draw both inline and floating formatted text boxes. Its floating
box is foreground/page-relative with `wrapNone`, anchored in the same
paragraph as `After.`; it does not push that body text to the right.
Its outer extent and internal transform differ by 155 EMU horizontally
and 165 EMU vertically. The inner text has its own WordprocessingML
paragraphs with direct 10/11 pt blue/red runs, not DrawingML `a:txBody`.
Replay with `python3 -B crates/rocx-layout/tests/fixtures/application-corpus/check_writer_text_boxes.py`
using Writer 25.8.7.3 and `pdftotext`. This is a Writer witness, not
evidence for adding a general WPS or floating-box layout profile.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_labeled_shapes.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-labeled-shape-*.docx
cargo test --locked -p rocx-layout --test labeled_shapes
python3 -B crates/rocx-layout/tests/fixtures/generate_floating_text_boxes.py
cargo test --locked -p rocx-layout --test floating_text_boxes
```
