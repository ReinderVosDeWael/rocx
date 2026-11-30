# Physical first/even page stories (#127)

`physical-variant-page-stories.docx` is generated with python-docx 1.2.0
from the [#107 generator](default-page-stories.md), without rocx. From the
repository root, using an environment with python-docx and lxml:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_variant_page_stories.py --generate
python3 -B crates/rocx-layout/tests/fixtures/generate_variant_page_stories.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-variant-page-stories.docx
```

The second command is read-only. Both generator modes verify package XML,
python-docx readback and the four-sheet prediction, and compare the entire
DOCX to a fresh generation. Core timestamps and ZIP entry order, timestamps
and modes are fixed. The last command uses the repository's pinned ECMA
Transitional schemas (configure `ROCX_SCHEMA_DIR` if needed).

## Stored and inherited slots

- The main document's internal settings relationship selects
  `word/config/page-story-settings.xml`. Its sole setting is an enabled
  `w:evenAndOddHeaders`. There is no `word/settings.xml`.
- Both NextPage sections have enabled `w:titlePg`. Neither section restarts
  page numbering.
- Section 0 stores the `first` header `First` and `even` header `Even`, each
  in its own part as one plain paragraph with one run. It retains the
  byte-identical default header `Alpha Delta` and default footer `Footer`.
- Section 1 stores no story references and inherits each of those four slots
  from section 0. No section defines a first or even footer, so selecting
  either footer slot yields no paint rather than falling back to `Footer`.

## Independent sheet prediction

Section 0's page height drops from 3080 to 2720 twips. Its 1000-twip top
margin, 720-twip bottom margin and 160-twip header/footer distances are
unchanged, leaving the #107 header and footer bands (840 and 560 twips).
Only the body shrinks, to 1000 twips or 3200 units (1/64 pt). That fits
three 894-unit rows at 12 pt with the pinned #107 font, but not four.
Section 1's geometry is unchanged and fits its two rows on one sheet.

| Sheet (1-based) | Section (0-based) | Body | Selected slot | Header | Footer |
|---:|---:|---|---|---|---|
| 1 | 0 | `Row 1`–`Row 3` | First | `First` | blank |
| 2 | 0 | `Row 4`–`Row 6` | Even | `Even` | blank |
| 3 | 0 | `Row 7` | Default | `Alpha Delta` | `Footer` |
| 4 | 1 | `Row 8`–`Row 9` | First | `First` (inherited) | blank |

Sheet 4 is even, but it is the first sheet of section 1, so the first-page
slot wins. These are fixture expectations, not observed engine rendering.
