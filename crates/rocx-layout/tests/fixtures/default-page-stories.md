# Physical default page stories (#107)

`physical-default-page-stories.docx` is generated with python-docx 1.2.0,
without rocx. From the repository root, using an environment with python-docx:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_default_page_stories.py --generate
python3 -B crates/rocx-layout/tests/fixtures/generate_default_page_stories.py
```

The second command is read-only. Both modes reopen the fixture with
python-docx, inspect the ZIP/XML separately, and compare the complete DOCX to a
fresh generation. Core timestamps and ZIP entry order, timestamps, and modes
are fixed.

## Source ownership

- Section 0 owns body paragraphs `[0, 7)`, containing `Row 1` through `Row 7`.
  Its `w:sectPr` is in paragraph 6's `w:pPr`, as in the
  [#105 fixture](next-page-sections.md); there is no empty separator.
- Section 1 owns `[7, 9)`, containing `Row 8` and `Row 9`. Its `w:sectPr`
  is the final child of `w:body`. Both sections explicitly specify `nextPage`
  and one column.
- Only section 0 has `w:headerReference` and `w:footerReference`, both
  `w:type="default"`. Their internal relationships in
  `word/_rels/document.xml.rels` target `word/header1.xml` (`Alpha Delta`)
  and `word/footer1.xml` (`Footer`). Section 1 has no local references;
  python-docx resolves each inherited story to the same physical part as in
  section 0. There are no first/even story variants or settings part.
- Every body and story paragraph has one plain run with one text element.
  There is no direct run formatting or paragraph formatting other than the
  section boundary. Latin size comes only from
  `w:docDefaults/w:rPrDefault/w:rPr/w:sz` (`w:val="24"`, 12 pt); Normal has
  no run or paragraph properties or base style. There is no document grid.

## Page geometry and expected repetition

| Metric | Section 0 (twips) | Section 1 (twips) |
|---|---:|---:|
| Page width × height | 1600 × 3080 | 2480 × 3360 |
| Left / right margin | 200 / 200 | 240 / 320 |
| Top / bottom margin | 1000 / 720 | 1040 / 760 |
| Header / footer distance | 160 / 160 | 200 / 200 |
| Gutter | 0 | 0 |
| Body width × height | 1200 × 1360 | 1920 × 1560 |
| Header room before body | 840 | 840 |
| Footer room after body | 560 | 560 |

With the pinned `../fonts/DejaVuSans-subset.ttf` at 12 pt, the row height is
894 layout units (1/64 pt). HarfBuzz measures `Row 1` through `Row 9` at
2331 units each. Section 0's 4352-unit body fits four rows per page, so the
first two pages should hold `Row 1`–`Row 4` and `Row 5`–`Row 7`. Section 1
starts the third page with `Row 8` and `Row 9`. No leading blank page is
expected.

Both stories should repeat on all three pages using the same two physical
parts. `Alpha Delta` measures 4477 units, so it wraps at the space at section
0's width of 3840 units and stays on one line at section 1's width of 6144
units. `Footer` measures 2445 units and fits at either width. The margins leave
2688 units for the header and 1792 for the footer in both sections; two header
rows (1788 units) and one footer row (894 units) fit without touching the body.
These are layout expectations, not an observed rocx rendering.

## Direct alignment variants

`physical-aligned-page-stories.docx` adds centered header and right-aligned
footer paragraphs to the same shared physical parts. The header wraps into
two lines at the first section width and one at the inherited section
width. `physical-justified-page-stories.docx` instead gives the footer
direct justification, which the guarded layout rejects.

Run `generate_default_page_stories.py --alignment-fixture aligned` or
`--alignment-fixture justified` with python-docx 1.2.0 to check the respective
fixture; add `--generate` to regenerate it. The generator verifies with
python-docx and XML/ZIP inspection that only the two story payloads differ
from the default fixture.
