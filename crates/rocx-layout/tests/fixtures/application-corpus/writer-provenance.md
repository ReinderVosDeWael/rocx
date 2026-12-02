# LibreOffice Writer corpus pair (#158)

`writer-single-column.docx` and `writer-two-columns.docx` are unmodified Writer
exports of the matching flat ODF sources. The repository authored the sources
and text for these tests; they and their exports are redistributable as
repository fixtures under the [repository license](../../../../../LICENSE).
No third-party documents or embedded fonts are included.

- Producer: `LibreOffice 25.8.7.3 580(Build:3)` on Linux x86-64.
- `docProps/app.xml` Application:
  `LibreOffice/25.8.7.3$Linux_X86_64 LibreOffice_project/580$Build-3`.
- Input: Writer Flat XML ODF Text (`.fodt`). Export filter: `Office Open XML Text`
  (Transitional DOCX).
- Export environment: headless, `LC_ALL=C.UTF-8`, `TZ=UTC`, a fresh
  `UserInstallation` for each input. No ZIP/XML postprocessing.

| File | SHA-256 |
| --- | --- |
| `writer-single-column.fodt` | `c3a7583f6fccbfb172665beec275002e65c4ae687be2e30459a8c18993b4cde7` |
| `writer-two-columns.fodt` | `057fa5ef026529c1af80b7cb214edae392a0e79b1a1d5163d711788788dd68f7` |
| `writer-single-column.docx` | `31b3685b27e1df49161741be2c36225d2e7ba6e0f94c9c133509818f9264f523` |
| `writer-two-columns.docx` | `750625eed975047ab481e816ca07866f9daf98c92fe70de0d3f375dbbefacc8f` |

## Export replay

From this directory, use the same Writer version. Export to scratch so the
original fixture bytes are not overwritten.

```sh
set -eu
scratch=$(mktemp -d "${TMPDIR:-/tmp}/rocx-writer.XXXXXX")
trap 'rm -r -- "$scratch"' EXIT
for name in writer-single-column writer-two-columns; do
  LC_ALL=C.UTF-8 TZ=UTC libreoffice \
    "-env:UserInstallation=file://$scratch/profile-$name" --headless \
    --convert-to 'docx:Office Open XML Text' --outdir "$scratch" "$PWD/$name.fodt"
done
/repositories/rocx/.venv/bin/python -B - "$scratch" <<'PY'
from pathlib import Path
import sys
from zipfile import ZipFile

for name in ("writer-single-column.docx", "writer-two-columns.docx"):
    with ZipFile(name) as original, ZipFile(Path(sys.argv[1]) / name) as replay:
        assert sorted(original.namelist()) == sorted(replay.namelist())
        assert all(original.read(p) == replay.read(p) for p in original.namelist())
        print(f"{name}: {len(original.namelist())} identical part payloads")
PY
```

Both replays matched all 10 package payloads byte-for-byte. Complete ZIP
bytes and ZIP entry timestamps differed; fixture hashes identify the retained
exports, not a byte-for-byte replay contract.

## Independent readback and native probe

`python-docx` 1.2.0 read one section and these three body paragraphs in each
original. Replacing the third paragraph's sole plain run, saving in memory,
and reopening read back the replacement without changing the other two
paragraphs. The in-memory rewrite is not a fixture.

1. `The orchard gate opens at dawn.`
2. `The next sheet starts here.`
3. `Editable orchard sentinel.`

Direct ZIP/XML inspection found exactly one `w:br w:type="page"` in each
original, as the last run of paragraph 1 (not `w:pageBreakBefore` on paragraph
2). The single-column section omits `w:cols` (one column by default); the
two-column section has `w:num="2"`, `w:equalWidth="true"`, and `w:space="340"`.
Removing that element in memory makes canonical `word/document.xml` identical
between the files; all other part payloads already match.

From the repository root, the pinned Transitional schema/OPC validator passed
both originals, each with six schema-covered parts:

```sh
/repositories/rocx/.venv/bin/python -B tools/validate_ooxml.py \
  --schema-dir /tmp/rocx-validation-schemas \
  crates/rocx-layout/tests/fixtures/application-corpus/writer-single-column.docx \
  crates/rocx-layout/tests/fixtures/application-corpus/writer-two-columns.docx
```

Native geometry probe, from repository root:

```sh
for name in writer-single-column writer-two-columns; do
  printf '%s: ' "$name"
  /repositories/rocx/target/debug/examples/next_page_sections \
    crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf \
    "crates/rocx-layout/tests/fixtures/application-corpus/$name.docx"
  printf 'exit=%s\n' "$?"
done
```

| Original | First native result |
| --- | --- |
| `writer-single-column.docx` | Exit 1: `Error: "section 0: unsupported gridCharSpace"` |
| `writer-two-columns.docx` | Exit 1: `Error: "section 0: unsupported columnCount"` |

Both contain Writer's `w:docGrid` with `w:type="default"`, `w:linePitch="600"`,
and `w:charSpace="32768"`. These are first observed rejections only, not an
inventory of all unsupported markup; neither result qualifies native layout
or editing for its source.

## Inherited font probe (#45)

`writer-inherited-fonts.docx` is a **derivative**, not an unmodified Writer
export. It retains Writer's literal inherited font declarations in
`docDefaults` and `Normal`, the body text, section settings, and package
payloads outside the main and styles parts. The generator removes unrelated
formatting from the two active inherited layers, rewrites explicit LTR
`start` to `left`, and expresses the physical page break as `pageBreakBefore`
on the next paragraph. Those adjustments isolate font admission from
unrelated guards. The control, `writer-inherited-fonts-latin-only.docx`,
removes only `eastAsia` and `cs` from those two active font declarations.
Unused styles are unchanged.

With the pinned DejaVu Sans bytes supplied under the authored name, both
probes produce the same two sheets and scalar hits. The non-Latin slot
names are absent from the font catalog. Previewing an ASCII insertion
keeps the inherited style payload intact. Reopening with a CJK, Devanagari,
RTL, or accented Latin insertion fails the font-slot profile before any
geometry is returned. These rejections do not classify those texts as the
same script; the profile deliberately does not route any of them.
In this face opening, the untouched single-column export first rejects
`w:jc="start"` and the untouched two-column export first rejects `columnCount`.

Reproduce and verify both derivatives with `python-docx` and `lxml`:

```sh
python -B crates/rocx-layout/tests/fixtures/application-corpus/generate_writer_inherited_fonts.py --check
```
