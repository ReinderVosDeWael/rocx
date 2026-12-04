# Layout test fonts

These fonts are fixture data only. Tests supply the pinned bytes; no system
font lookup is required.

## DejaVu Sans

`DejaVuSans-subset.ttf` is a 52,736-byte test subset of DejaVu Sans 2.37
(Debian `fonts-dejavu-core` 2.37-8, regular face). Source:
<https://dejavu-fonts.github.io/>. See [LICENSE.txt](LICENSE.txt).

The subset was generated with HarfBuzz 10.2.0 using
`hb_subset_input_unicode_set`, with otherwise default subset options:
U+0020–007E, U+00A0–00FF, U+0300–036F, U+2010–2026, and U+1F600.
The subset retains OpenType substitutions and positioning for the tests.

SHA-256:

- Source: `ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280`
- Subset: `ac6e1cd9abc68c06cd7a56ea128d79b55fc0af4bc0be247b9f3737bf01ee11e4`

## DejaVu Sans Bold mixed-face witness (#45 / #54)

`DejaVuSans-Bold-subset.ttf` uses the exact same HarfBuzz 10.2.0
selection as the regular subset, from the genuine bold face in Debian
`fonts-dejavu-core` 2.37-8. See [LICENSE.txt](LICENSE.txt).

- Source: `5c1247acef7f2b8522a31742c76d6adcb5569bacc0be7ceaa4dc39dd252ce895`
- Subset (46,716 bytes): `a8af352a6475348ef855f1b1bbb58c3aee4a12cf5137af6d238c5af4a1f1975a`

```sh
python3 -B generate-dejavu-bold-subset.py \
  /usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf DejaVuSans-Bold-subset.ttf
uv run --offline --no-project --with fonttools==4.63.0 python -B \
  probe-dejavu-weight-pair.py . --subsets
```

Both subsets retain UPEM 2048, ascent 1901, descent −483, and zero leading.
`A` collides at glyph ID 34 but has a different outline and advance;
regular `fi` uses ID 347 and bold `fi` uses ID 326. The full-font and subset
probes agree on advances, extent measurements, and the 4669-unit mixed
line at 12 pt. These subsets are test resources, not a DOCX weight catalog.

## DejaVu Sans Oblique numbering witness (#49)

`DejaVuSans-Oblique-subset.ttf` is the genuine DejaVu Sans 2.37 Oblique
face from Debian `fonts-dejavu-core` 2.37-8. It uses the Book font's
HarfBuzz 10.2.0 subset ranges and shares its UPEM, `hhea` and `OS/2`
vertical metrics. Its `post` italic angle is −11°. See [LICENSE.txt](LICENSE.txt).

- Source: `2d7b524ce7d51db78591b4e19c8185b89f3af0aa6534c5e524cf0c6f4ea673de`
- Subset (53,532 bytes): `ff1046f09ad200d2713f8b8e9309efaff8c3f08e4b5cba31fff012dc9a16945e`

```sh
python3 -B generate-dejavu-oblique-subset.py \
  /usr/share/fonts/truetype/dejavu/DejaVuSans-Oblique.ttf DejaVuSans-Oblique-subset.ttf
```

## Noto Sans derivative (#159)

`NotoSans-subset.ttf` is a 23,936-byte subset of Noto Sans Regular 2.004
from Debian `fonts-noto-core` 20201225-2 (`/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf`).
Upstream: <https://github.com/notofonts/noto-fonts>. It is distributed solely
under SIL OFL 1.1; see [LICENSE-NotoSans.txt](LICENSE-NotoSans.txt) for the
full license and the font and Debian upstream copyright notices. Neither
the source font's name records nor `/usr/share/doc/fonts-noto-core/copyright`
declares a Reserved Font Name. The source identifies Noto as a Google LLC
trademark. The derivative uses **Rocx Layout Fixture Sans** as its internal
family name, with its own full, unique, and PostScript names. The file name
identifies the source, not the derivative's family name. Embedded copyright,
trademark, and OFL notices are unchanged.

Regenerate from this directory using Python 3 and HarfBuzz 10.2.0 (Debian
`libharfbuzz0b` and `libharfbuzz-subset0` 10.2.0-1):

```sh
python3 -B generate-noto-subset.py /usr/share/fonts/truetype/noto/NotoSans-Regular.ttf NotoSans-subset.ttf
sha256sum NotoSans-subset.ttf
```

The Unicode cmap is limited to printable ASCII (U+0020–007E).
HarfBuzz's default glyph closure retains OpenType shaping, including the
`fi` ligature. Generation also retains source name IDs 0–14, then replaces
IDs 1, 3, 4, and 6 and rebuilds the TrueType checksums.

SHA-256:

- Source: `89c3c497f618fdaa0b2d1e98fef93582f28c71debd2c4a8cdf41f190ced2909d`
- Debian copyright file: `075f91382875da1c4b491f1facf2586f55448705133264d98ce15cab6211b125`
- Subset: `0afd785d3eb73a66dcd69e9c9fa64426705d07b4812d6945aa60731812c5c208`

HarfBuzz 10.2.0 shaped the following probes with default features:

| Fixture | UPEM | `A` glyph ID | `A` extents (x/y bearing, width/height in font units) | `fi` glyph IDs | `f` and `i` shaped separately |
| --- | ---: | ---: | --- | --- | --- |
| Noto derivative | 1000 | 34 | `(0, 717, 638, -717)` | `[108]` | `[71]`, `[74]` |
| DejaVu Sans | 2048 | 34 | `(16, 1493, 1368, -1493)` | `[347]` | `[71]`, `[74]` |

`A` collides by glyph ID but has different normalized outline extents.
An independent Pillow/FreeType rendering of `A` at 72 px on an identical
baseline differed at 637 pixels. Use `fi` within one shape span versus
`f` and `i` in separately shaped spans to exercise keep/split behavior.

## Synthetic English localization witness (#45)

`EnglishWitness.ttf` is a 1,044-byte, repository-generated fixture, not
derived from any real font. Its Latin `ENG` LangSys has an exclusive
`locl` feature substituting glyph 3 (advance 1,000) for the default glyph 2
(advance 500) on ASCII `A`, at 1,000 units per em. The outline also changes.
Generate or verify it with
[`generate_named_language.py`](../fixtures/generate_named_language.py)
using fontTools 4.63.0 and python-docx 1.2.0.

SHA-256: `0c5e0d071b157c77a5269b3efe415061cc32f946eca08d8cbbf3719391f0eedb`.
