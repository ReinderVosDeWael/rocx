# Physical font-size fixture (#99)

`physical-font-sizes.docx` is independent of the #98 fixture and the layout
engine. It was generated with python-docx 1.2.0:

```sh
python3 crates/rocx-layout/tests/fixtures/generate_font_sizes.py --generate
python3 crates/rocx-layout/tests/fixtures/generate_font_sizes.py
```

The second command verifies the checked-in bytes without writing. Both modes
reopen the DOCX with python-docx, inspect `word/document.xml` and
`word/styles.xml`, and compare the entire package to a fresh generation.

## Effective sizes

`FixtureSizeBase` is a paragraph style with Latin `<w:sz w:val="21"/>`
(10.5 pt) and no base style. `FixtureSizeDerived` uses
`<w:basedOn w:val="FixtureSizeBase"/>` and has no own run properties.
The only direct run formatting is Latin `<w:sz w:val="39"/>` (19.5 pt)
on the middle run of paragraph 0. The fixture retains only Latin size from
the template defaults, since the size-aware profile does not yet resolve
theme fonts, language, complex-script size, or automatic line spacing.
The document default does not supply the size of any listed span.

Offsets are zero-based, half-open Unicode scalar ranges within each body
paragraph, not UTF-8 bytes or UTF-16 code units. Adjacent runs with the same
effective size form a single span.

| Body paragraph | Assigned style | Runs (escapes show exact scalars) | Scalar span | Points | Half-points | 1/64 pt |
|---:|---|---|---|---:|---:|---:|
| 0 | Derived | `"small "`, `"e\u0301😀"`, `" tail"` | `[0, 6)` | 10.5 | 21 | 672 |
| 0 | Derived | | `[6, 9)` | 19.5 | 39 | 1248 |
| 0 | Derived | | `[9, 14)` | 10.5 | 21 | 672 |
| 1 | Base | `"of"`, `"fice"` | `[0, 6)` | 10.5 | 21 | 672 |
| 2 | Derived | `"One plain run"` | `[0, 13)` | 10.5 | 21 | 672 |

Paragraph 0 contains decomposed `e` + U+0301 at `[6, 8)` and the astral
U+1F600 at `[8, 9)`. Both graphemes are wholly inside the same effective
size span. Paragraph 1 splits `office` at scalar 2 without introducing a
size or word boundary. Paragraph 2 is a direct body paragraph with one plain
`w:r/w:t`, no direct run properties, and no fields or annotations, making
it the edit target.

## Page metrics

One horizontal, left-to-right, single-column section, with no header/footer
references or direct paragraph formatting beyond style assignment. The pinned
`../fonts/DejaVuSans-subset.ttf` covers the text for layout checks.

| Metric | Twips | 1/64 pt |
|---|---:|---:|
| Width | 1441 | 4611 |
| Height | 1680 | 5376 |
| Left margin | 200 | 640 |
| Right margin | 179 | 573 |
| Top margin | 201 | 643 |
| Bottom margin | 199 | 637 |

Round each stored metric separately; the resulting body width and height are
3398 and 4096 layout units, respectively. These are source metrics, not an
oracle for wrap, glyph placement, or row height.
