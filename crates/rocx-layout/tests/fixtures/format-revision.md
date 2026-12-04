# Direct bold format revision controls (#54)

Four independent python-docx packages isolate a direct bold change on
`Alpha Delta` within `See Alpha Delta now`. Each tracked package differs
from its control only by `w:rPrChange`, which records the opposite prior
weight. The current regular weight is explicit `w:b w:val="0"`.

| Pair | Current weight | Prior weight in tracked package |
| --- | --- | --- |
| `regular-tracked` / `regular-control` | Regular | Bold |
| `bold-tracked` / `bold-control` | Bold | Regular |

Use `open_weight_pair_format_revision_pages` (Rust/Python) or
`openWeightPairFormatRevisionPages` (JavaScript) with the pinned DejaVu
Sans Book/Bold pair. Each tracked file matches its current-weight control
for row geometry and glyph face selection. The tracked paragraph is
selectable but read-only; a neighboring preview changes `After` to
`Af!ter` and preserves the revision markup. The single-face sized
sectioned opener still rejects the direct weight. These fixtures do not
establish Word placement or an original/review display policy.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_format_revision.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-format-revision-*.docx
```

Use `--generate` to regenerate the packages.
