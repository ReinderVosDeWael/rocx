# Direct bold format revision controls (#54)

Four independent python-docx packages isolate a direct bold change on
`Alpha Delta` within `See Alpha Delta now`. Each tracked package differs
from its control only by `w:rPrChange`, which records the opposite prior
weight. The current regular weight is explicit `w:b w:val="0"`.

| Pair | Current weight | Prior weight in tracked package |
| --- | --- | --- |
| `regular-tracked` / `regular-control` | Regular | Bold |
| `bold-tracked` / `bold-control` | Bold | Regular |

The single-face sized sectioned opener rejects all four at `w:b`,
including explicit `w:b w:val="0"`. It does not reach `w:rPrChange`.
When a pinned regular/bold final-view profile admits these fixtures, compare each
tracked file against its matching current-weight control for row geometry
and paint. Keep the tracked paragraph selectable but not editable, and
verify that an edit to `After` preserves the revision. These fixtures do
not establish Word placement or an original/review display policy.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_format_revision.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-format-revision-*.docx
```

Use `--generate` to regenerate the packages.
