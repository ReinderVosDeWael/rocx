# Physical numbering label alignment (#49)

The left, center and right controls change only the alignment of a
default-indent decimal label. At a 36 pt page margin, the first body
caret remains at the 72 pt default tab. Center and right move the
label before the margin anchor, not the tab or later body rows.
Generated ink is not a source hit. The right-aligned control with a
10 pt margin rejects because the label would extend outside the page.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_numbering_alignment.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-numbering-alignment-*.docx
cargo test --locked -p rocx-layout --test numbering_alignment
```
