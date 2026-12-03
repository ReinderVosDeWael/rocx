# Mixed-weight fixed-grid cell witness (#50)

The independent `python-docx` inputs `physical-weight-cell-{regular,off,bold}.docx`
contain a two-column fixed grid with explicit table-wide margins and
unsplittable, content-sized rows. The first cell has three runs: `Go `,
`Office`, ` now`. Only the middle run's direct `w:b` differs between inputs.
The generator checks all non-document ZIP payloads and verifies that removing
that one property restores the regular main document XML byte for byte.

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
This is a Writer observation, not desktop Word fidelity or current rocx
admission. The existing rocx weight-pair opener is still for locked controls.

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
