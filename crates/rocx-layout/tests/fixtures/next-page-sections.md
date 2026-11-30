# Physical NextPage sections (#105)

`physical-next-page-sections.docx` is generated with python-docx 1.2.0,
without rocx. From the repository root, using an environment with python-docx:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_next_page_sections.py --generate
python3 -B crates/rocx-layout/tests/fixtures/generate_next_page_sections.py
```

The second command is read-only. Both modes reopen the DOCX with python-docx,
inspect raw XML and OPC relationships separately, and compare the complete
ZIP to a fresh generation. Core timestamps, ZIP entry order, timestamps,
and file modes are fixed.

## Source ownership

| Body paragraph | Text | Physical section | Section properties |
|---:|---|---:|---|
| 0 | `First` | 0 | None |
| 1 | `Alpha Delta` | 0 | Paragraph-terminal `w:pPr/w:sectPr` owns section 0 |
| 2 | `Alpha Delta` | 1 | None |
| 3 | `Second` | 1 | None |

The direct terminal `w:body/w:sectPr` owns section 1. The zero-based,
end-exclusive body ranges are `[0, 2)` and `[2, 4)`. The generator moves
python-docx's intermediate `sectPr` onto paragraph 1 and removes the
otherwise empty separator paragraph. Both sections have explicit
`w:type w:val="nextPage"` and `w:cols w:num="1"`. Section type specifies
how the owning section starts; the first section starts on page 0, not
after a leading blank page. Section 1 starts on a new page before paragraph 2,
not before paragraph 1.

Every paragraph contains exactly one plain run. Normal supplies 12 pt text
with no paragraph properties or base style. There are no direct line/page
breaks, inherited spacing or keep flags, document grid, headers, or footers.
Paragraphs 0 and 3 are distinct targets for later text-edit tests; neither
carries the section properties. For edited output, independently check that
both `sectPr` elements retain their locations and geometry, and that all
non-main ZIP payloads retain their original bytes.

## Metrics and expected layout

| Metric | Section 0 twips | Section 0 (1/64 pt) | Section 1 twips | Section 1 (1/64 pt) |
|---|---:|---:|---:|---:|
| Page width | 1600 | 5120 | 2480 | 7936 |
| Page height | 1800 | 5760 | 2200 | 7040 |
| Left margin | 200 | 640 | 240 | 768 |
| Right margin | 200 | 640 | 320 | 1024 |
| Top margin | 200 | 640 | 280 | 896 |
| Bottom margin | 240 | 768 | 360 | 1152 |
| Body width | 1200 | 3840 | 1920 | 6144 |
| Body height | 1360 | 4352 | 1560 | 4992 |
| Header and footer distances (each; no stories) | 100 | 320 | 120 | 384 |
| Gutter | 0 | 0 | 0 | 0 |

At 12 pt, the pinned `../fonts/DejaVuSans-subset.ttf` (2048 units/em;
ascent 1901, descent −483, gap 0) yields rounded ascent 713 and descent
181, for a row height of 894 layout units. HarfBuzz independently measured
the text advances below. Expected rows use scalar ranges with exclusive ends
and page-local coordinates in layout units:

| Page | Paragraph | Scalar range | Width | Left | Top |
|---:|---:|---|---:|---:|---:|
| 0 | 0 | `[0, 5)` | 1616 | 640 | 640 |
| 0 | 1 | `[0, 6)` | 2428 | 640 | 1534 |
| 0 | 1 | `[6, 11)` | 2049 | 640 | 2428 |
| 1 | 2 | `[0, 11)` | 4477 | 768 | 896 |
| 1 | 3 | `[0, 6)` | 2826 | 768 | 1790 |

The first page could fit four rows (3576 units); only three are expected
because `nextPage` forces the transition. The shared text wraps on page 0
but fits unbroken on page 1. No blank page or separator row is expected.
These are layout expectations, not an observed rocx layout run.
