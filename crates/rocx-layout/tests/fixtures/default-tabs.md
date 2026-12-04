# Explicit default left-tab interval (#46)

Each DOCX has `A<Tab>B<Tab>C` on the first row and `MMMM<Tab>D`
on the second, with identical formatting and body width. The two
periodic cases differ only in `w:defaultTabStop` (300 versus 480 twips).
Each `-explicit` companion adds paragraph stops at positive multiples of
that pitch within the 1,200-twip text width. The `MMMM` prefix passes the
first stop, so this exercises skipping stops as well as using successive
ones.

Writer 25.8.7.3 headless PDF export with Poppler `pdftotext -bbox` reports
the same two row groups and these origins relative to the first word in
the row:

| Default pitch (twips) | `B` (pt) | `C` (pt) | `D` (pt) |
| ---: | ---: | ---: | ---: |
| 300 | 15 | 30 | 45 |
| 480 | 24 | 48 | 48 |

The periodic and explicit pairs agree in Writer and under the rocx
sized sectioned opener with the pinned font. The first two paragraphs
provide hits and selections but reject body edits. A neighboring
preview updates `After` without rewriting settings or either tab row.
Keep implicit defaults,
mixed or inherited stops, tab clears, indentation, leaders and soft
wrapping outside this witness. It does not establish desktop Word behavior.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_default_tabs.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-default-tabs-*.docx
TMPDIR=/tmp/opencode python3 -B crates/rocx-layout/tests/fixtures/probe_default_tab_writer.py
```
