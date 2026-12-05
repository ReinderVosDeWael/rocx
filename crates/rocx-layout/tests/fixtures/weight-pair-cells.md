# Mixed-weight fixed-grid cell witness (#50)

The independent `python-docx` inputs `physical-weight-cell-{regular,off,bold}.docx`
contain a two-column fixed grid with explicit table-wide margins and
unsplittable, content-sized rows. The first cell has three runs: `Go `,
`Office`, ` now`. Only the middle run's direct `w:b` differs between inputs.
The generator checks all non-document ZIP payloads and verifies that removing
that one property restores the regular main document XML byte for byte.

The `centered` fixture adds only `w:pPr/w:jc="center"` to the first
body paragraph of the bold fixture. The weighted opener centers
that paragraph without moving or reshaping the weighted cells.
Other paragraph properties are not part of this increment.
The `look` fixture adds the catalog's `04A0` table look to the
centered fixture. It has no effect with the inert default table
style; contradictory look flags and active default table style
formatting remain rejected.
The `direct-margins` and `inherited-margins` pair has identical
insets (0 twips vertically, 108 twips horizontally). The latter
removes only the direct `w:tblCellMar` and reads the four values from
an inert `TableNormal`. The weighted glyphs, rows and cell coordinates
must agree. Missing authoring authority is still rejected.
At the shorter page height, `kept-rows` moves the entire first
row to the next page; `omitted-rows` removes only the two direct
row properties and splits that row after its first visual band.
The pinned faces have equal vertical metrics, and every cell
must satisfy the existing uniform-band check. This does not admit
explicit `cantSplit=false`, mixed sizes, or conditional row styles.
The `next-page` fixture ends the table's section with a direct
boundary and sets a different width for the following section.
The table remains in its first section, and the neighboring edit
uses the second section's source positions and width. Non-NextPage breaks
are still rejected. The `stories` fixture adds first/even selection and
inheritance with no margin-story body hit; `stories-wrong-face` requests
an unpinned family and is rejected.
`generate_weighted_style_authority.py` adds inactive complex size and
inherited English to the kept-row spacing control, comparing a literal
DejaVu face with the same face selected through a related theme. The
otherwise identical Cambria-theme control rejects before geometry.
`generate_pinned_header_spacing.py` compares an unspaced header and an
otherwise identical header with inherited 200-twip after spacing and
auto 276/240 line spacing. The two header paragraphs stay inside the
margin and outside body hits. The narrower band rejects the trailing
reservation; the footer control rejects inherited spacing.
`generate_weighted_spacing.py` adds 200 twips of inherited after space
and a 276/240 automatic line advance. `spaced-kept` keeps the same glyphs
and ink boxes but reserves more space in the explicitly kept rows.
`spaced-omitted` removes only the first `w:cantSplit` and rejects;
the split-row layout does not yet model the additional advance.

## Writer split-row spacing observations

Starting with both `generate_weighted_spacing.py` outputs, an independent
probe changed only the page height using `python-docx`. Writer 25.8.7.3
exported PDF with system DejaVu Sans. `pdftotext -bbox-layout` measured:

| Height | First row with `cantSplit` omitted | Second row / `After` |
| --- | --- | --- |
| 58 pt | Both lines on sheet 2, at 10.01 and 26.11 pt | Sheets 3 and 4 |
| 63 and 68 pt | First line on sheet 1 at 36.11 pt; continuation on sheet 2 at 10.01 pt | Both on sheet 3 |
| 73 pt | Same first-row split | Second row on sheet 2 at 36.06 pt; `After` on sheet 3 |
| 78 and 83 pt | Both lines on sheet 2, at 10.01 and 26.11 pt | Both on sheet 3 |

With explicit `cantSplit`, both first-row lines remained on sheet 2
at each height. The split witness restarts at the top margin rather
than carrying the in-row leading ahead of the continuation. Do not
infer a general placement threshold from these observations. This
is neither desktop Word evidence nor an acceptance oracle for Rocx.

## Original weight-only controls

Writer 25.8.7.3, with the system DejaVu Sans Book/Bold pair, exported each input
as a single 150 × 130 pt sheet. The first cell's usable width is 84.5 pt.
`pdffonts` reports Book only for regular and off, and Book plus Bold for bold.
`pdftotext -bbox-layout` reports these top positions in PDF points:

| Input | `Office` top | `now` top | `Right` top | `After` top |
| --- | ---: | ---: | ---: | ---: |
| Regular | 26.015 | 26.015 | 26.015 | 60.015 |
| Off | 26.015 | 26.015 | 26.015 | 60.015 |
| Bold | 26.015 | 40.015 | 26.015 | 74.015 |

The bold word is 38.784 pt wide in the PDF text boxes versus 34.968 pt for
regular (34.956 pt for off). Regular and off match row placement, not exact
coordinates. Bold moves the third word to a second line without moving the
sibling cell's first line, and moves the following body paragraph down.
This is a Writer observation, not desktop Word fidelity. In the separate
rocx weight-pair table profile, regular and off have identical geometry;
the first cell measures 5380 units on one line. Bold wraps `now` to the
second line (widths 4039 and 1585 layout units). The sibling cell's first
line stays put and the following body paragraph moves down. Cell scalars
have no body caret or hit; editing `After` to `Af!ter` preserves the table.
The cross-host consumer checks compare exact preview bytes, and the separate
Firefox renderer checks compare SVG and decoded cell ink.

To regenerate (omit `--generate` to check the committed bytes):

```sh
uv run --offline --no-project --with python-docx==1.2.0 python -B \
  crates/rocx-layout/tests/fixtures/generate_weight_pair_cells.py --generate
```

To repeat the Writer observation with a fresh profile:

```sh
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
libreoffice -env:UserInstallation="file://$scratch/profile" --headless \
  --convert-to pdf --outdir "$scratch" \
  crates/rocx-layout/tests/fixtures/physical-weight-cell-{regular,off,bold}.docx
for pdf in "$scratch"/*.pdf; do
  pdffonts "$pdf"
  pdftotext -bbox-layout "$pdf" -
done
```
