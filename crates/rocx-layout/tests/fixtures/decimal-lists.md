# Physical decimal lists (#109)

`physical-decimal-lists.docx` is generated with python-docx 1.2.0, without
rocx. From the repository root, in an environment with python-docx:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_decimal_lists.py --generate
python3 -B crates/rocx-layout/tests/fixtures/generate_decimal_lists.py
```

Both commands reopen the DOCX with python-docx, check raw ZIP/XML separately,
and compare the complete package to fresh generation. The second command is
read-only. Core timestamps and ZIP entry order, timestamps, and modes are fixed.

## Body and expected labels

| Body index | Stored paragraph text | Direct `numId` | Expected label |
|---:|---|---:|---|
| 0 | `Before` | — | — |
| 1 | `First` | 1 | `1.` |
| 2 | `Between` | — | — |
| 3 | `Alpha Delta Alpha Delta` | 1 | `2.` |
| 4 | `Other` | 2 | `1.` |
| 5 | `Again` | 1 | `3.` |
| 6 | `Second` | 2 | `2.` |
| 7 | `After` | — | — |

Each paragraph has one unformatted `w:r/w:t`; neither the label nor the
separator is stored in its text. Only the numbered paragraphs have
`w:pPr`, containing just a direct `w:numPr` with `w:ilvl w:val="0"`
and `numId`. In `word/numbering.xml`,
both concrete instances refer to abstract ID `0`, with no overrides. That
abstract has `singleLevel` and only level 0: `start=1`, `decimal`,
`lvlText="%1."`, `lvlJc="left"`, and explicit `suff="tab"`. It has no style
links or label run formatting. Ordinary paragraphs do not change either
counter, and switching instances does not reset an already active counter.

## Section and expected indents

The final body `w:sectPr` explicitly specifies `nextPage` and one column.
The page is 2200 × 4400 twips with 200-twip margins on all four sides and
zero gutter. There is no grid, header, footer, or settings part. Latin
size is supplied only by `w:docDefaults/w:rPrDefault/w:rPr/w:sz` (`24`
half-points); Normal has no base style or paragraph or run properties.

Level 0's `w:pPr/w:ind` has left indent 600 and hanging indent 480 twips.
Its `w:pPr/w:tabs` contains one explicit numbering stop,
`<w:tab w:val="num" w:pos="600"/>`, so the separator does not depend
on implicit default tab stops.
Relative to the body left edge, the label starts at 120 twips and list
text starts at 600 twips on both the first and continuation lines.
Ordinary paragraphs start at the body left edge. The 1800-twip body
leaves 1200 twips (60 pt) for list text. At 12 pt with the pinned
DejaVu Sans subset, even `Alpha Delta` measures about 70 pt (see the
[default page stories fixture](default-page-stories.md#page-geometry-and-expected-repetition)),
so `Alpha Delta Alpha Delta` must wrap. The text has spaces and no stored
breaks. All other fixture paragraphs are short enough for one line.
These are layout expectations, not observations used to generate or
verify the source package.

## Start-only concrete override

`physical-decimal-start-override.docx` adds only one level-0
`w:startOverride` of 7 to instance 1. Instance 2 still starts at the
shared abstract's 1. In source order the labels are `7.`, `8.`, `1.`,
`9.`, `2.`. The same generator checks the package difference and
independent `python-docx` body text. The layout tests compare warm and
cold geometry, hit behavior, and exact preview bytes across hosts.
