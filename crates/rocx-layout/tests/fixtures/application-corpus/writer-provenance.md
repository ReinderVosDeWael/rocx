# Application corpus: Writer exports and repository controls

[Forgejo #13](http://forgejo.home/reinder/rocx/issues/13) continues the
[original Writer corpus work](https://github.com/ReinderVosDeWael/rocx/pull/160).
This directory has no Microsoft Word-authored reference document.

## Writer provenance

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

## Reproduce the checks

From the repository root, use the pinned Writer build above, `python-docx`
1.2.0, and the pinned Transitional schemas used by
[`validate_ooxml.py`](../../../../../tools/validate_ooxml.py). The script
uses a fresh scratch profile for each export and writes edited copies to
scratch, never over the originals.

```sh
export CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo build --locked -p rocx-layout --example next_page_sections
cargo build --locked -p rocx --bin rocx
cargo test --locked -p rocx-layout --test application_corpus
python -uB crates/rocx-layout/tests/fixtures/application-corpus/check.py \
  --schema-dir "$ROCX_SCHEMA_DIR"
```

Both replays matched all 10 package payloads byte-for-byte. Complete ZIP
bytes and ZIP entry timestamps differed; fixture hashes identify the retained
exports, not a byte-for-byte replay contract.

## Independent readback and ordinary editor evidence

`python-docx` 1.2.0 read one section and these three body paragraphs in both
originals and both replays:

1. `The orchard gate opens at dawn.`
2. `The next sheet starts here.`
3. `Editable orchard sentinel.`

Direct ZIP/XML inspection found exactly one `w:br w:type="page"` in each
original, as the last run of paragraph 1 (not `w:pageBreakBefore` on paragraph
2). The single-column section omits `w:cols` (one column by default); the
two-column section has `w:num="2"`, `w:equalWidth="true"`, `w:space="340"`,
and `w:sep="false"`.
Removing that element in memory makes canonical `word/document.xml` identical
between the files; all other part payloads already match.

The ordinary `rocx` editor CLI saved a copy with the third paragraph changed
to `Edited orchard sentinel.` in each original. Independent `python-docx`
readback found precisely that change. Only `word/document.xml` changed; after
restoring that text in memory, its canonical XML tree matches the original.
The pinned Transitional schema and OPC validator passed for both originals
and both edited copies (six schema-covered parts each). These outputs are
not corpus inputs or layout preview exports.

| Ordinary-editor output (checked, not retained) | Observed SHA-256 |
| --- | --- |
| Single-column save copy | `01ef10928e025ceb15195ef49554b116facb48662b8066b2f47bdef82014cff8` |
| Two-column save copy | `a8de88c5bc3275ad4848eaaff45d21ad9919dbc88c840bca27c4c4ce7eb0a135` |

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

`writer-inherited-fonts-logical-start.docx` is a third **derivative**. It is
the same probe as `writer-inherited-fonts.docx` except it keeps Writer's
direct `w:jc="start"` (and, as in the control, direct `w:bidi="0"`).
Its SHA-256 is
`acd0250aff66b9aed26e41ee8eb79e16083421475629868fa9e936cf83a6dc10`.
The two spellings produce the same sheets, rows, glyphs, and scalar hits.
A preview edit on the second sheet preserves the logical alignment and its
LTR switch.

`writer-inherited-fonts-inline-break.docx` is a fourth **derivative**. Its
only changed payload relative to the original is `word/styles.xml`, with the
same isolated face and size declarations as the other probes. Its SHA-256 is
`73537e34621fe84ae5e6a458100d018354358f03bf1dfa3f2b34bd4ca572cd36`.
It keeps the byte-identical Writer document part, including the inline break
run. Its sheets and source offsets match the logical-start break-before
control. The break paragraph is read-only; previewing a successor insertion
preserves the break and all other markup (checked on canonicalized XML).

Reproduce and verify the derivatives with `python-docx` and `lxml`:

```sh
python -B crates/rocx-layout/tests/fixtures/application-corpus/generate_writer_inherited_fonts.py --check
```

## Admission, not pagination fidelity

First native result for `open_sized_section_pages` with the pinned DejaVu Sans
fixture font. These results were first observed on `f470652` and are still
covered by the application corpus test. A rejection produces no geometry
and is not an inventory of all incompatible properties.

| Input | Producer evidence | First result |
| --- | --- | --- |
| Writer single-column original, replay, and edit | Pinned Writer replay above | `styles: unsupported inherited run property w:rFonts` |
| Writer two-column original, replay, and edit | Pinned Writer replay above | `styles: unsupported inherited run property w:rFonts` |
| [Bundled default](../../../../rocx-core/assets/README.md) | python-docx 1.2.0 and repository `w:zoom` correction | `section 0: empty section range is unsupported` |
| [Branded report template](../../../../../docs/website/branded_report_template.docx) | [Repository generator](../../../../../examples/branded_report_template.py) and python-docx 1.2.0 lock at `b4591c4` | `styles: unsupported w:spacing in w:pPr` |
| [Two-level list control](../two-level-lists.md) | Independent python-docx fixture generator; not Writer or Word | Supported synthetic snapshot: two sheets and seven labels |

The original Writer baseline rejected `gridCharSpace` (single column) and
`columnCount` (two columns). Those are historical observations, not the
current first diagnostics for the sized opener. With the separately opted-in
named-face section opener, on `dca9f42` the untouched single-column original
first rejected `w:jc="start"`. The explicit LTR guard moved the rejection to
`body block 0: run 1: unsupported inline break; expected an ordinary line
break` on `9542063`. The shared trailing-break guard now accepts the authored
break pair; the untouched file is still rejected at
`styles: unsupported inherited run property w:kern`. The two-column original
still rejects `section 0: unsupported columnCount` in that opener.

### Inherited kerning investigation (Forgejo #13)

The unchanged single-column original has `w:kern w:val="2"` in both
`docDefaults/rPrDefault/rPr` and the selected `Normal` style, alongside
`w:sz w:val="24"`. The values are half-points. The
[OOXML rule](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.wordprocessing.kern?view=openxml-3.0.1)
turns kerning on at or above the inherited threshold when the setting is
specified; under that rule a 12 pt run activates `2` and `24` but not `25`
or `200`. This differs from selecting a Boolean value whenever `w:kern`
appears.

The native witness in `crates/rocx-layout/src/text.rs` shapes `AVAVAVAVAVAV`
as left-to-right Latin with Rustybuzz 0.20.1. The default feature list
(`&[]`) matches explicit `kern=1` in glyphs, clusters and positions for the
two pinned fixture faces. Explicit `kern=0` gives greater advances. The
production layout path used the enabled width at every tested size; the
12 pt threshold in this experiment is hypothetical, not imported:

| Font | Effective size (half-points) | Default / `kern=1` width | `kern=0` width |
| --- | ---: | ---: | ---: |
| DejaVu Sans subset | 23 | 5524 | 6042 |
| DejaVu Sans subset | 24 | 5764 | 6305 |
| DejaVu Sans subset | 25 | 6004 | 6567 |
| Noto Sans derivative | 23 | 5148 | 5471 |
| Noto Sans derivative | 24 | 5371 | 5709 |
| Noto Sans derivative | 25 | 5595 | 5947 |

Native widths are in 1/64 pt. The production shaper groups by size and does
not receive a kerning threshold, feature range or activation state.

The independent [Writer PDF probe](probe_writer_kerning.py) substitutes the
same string into a copy of the FODT source, then exports it with pinned
Writer, without ZIP/XML postprocessing. This is a fresh export of the probe
source, **not** the untouched repository export. Four labeled scratch
**derivatives** change just the two inherited kerning values in the styles
payload. All use the same inherited 12 pt DejaVu Sans. Writer and Poppler 25.03.0
reported these PDF word boxes:

| Input | Half-point value | `xMin` (pt) | `xMax` (pt) |
| --- | ---: | ---: | ---: |
| Fresh Writer export | 2 | 70.950 | 161.034 |
| Derivative | 24 | 70.950 | 161.034 |
| Derivative | 25 | 70.950 | 161.034 |
| Derivative | 200 | 70.950 | 161.034 |
| Derivative | 0 | 70.950 | 169.362 |

The two positive values above the run size did not change the extracted
geometry, while the zero control did. The pinned Writer source explains the
distinction: [import](https://github.com/LibreOffice/core/blob/libreoffice-25.8.7.3/sw/source/writerfilter/dmapper/DomainMapper.cxx#L2446-L2448)
sets `CharAutoKerning` from `nIntValue != 0`, and
[export](https://github.com/LibreOffice/core/blob/libreoffice-25.8.7.3/sw/source/filter/ww8/docxattributeoutput.cxx#L8273-L8279)
writes that Boolean multiplied by two. This is not proof of OOXML threshold
behavior or Microsoft Word fidelity, and PDF word boxes are not a
cross-engine advance comparison.

No admission guard changed. The next blocker remains
`styles: unsupported inherited run property w:kern`. An active-only future
slice needs to prove that the **authored effective** size of every accepted
run meets its effective inherited threshold and that the accepted fonts'
shaping path applies kerning in that scope. Do not infer the authored size
from a caller's fallback. Supporting runs below the threshold also needs
validated feature selection at shaping boundaries and cache identity that
includes the effective state. The two-font witness alone is not a
guarantee for arbitrary catalog faces.

Reproduce from the repository root with `python-docx` 1.2.0, the pinned
Writer build, the original DejaVu Sans font documented in
[`fonts/README.md`](../../fonts/README.md), and Poppler `pdftotext`:

```sh
CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 \
  cargo test --locked -p rocx-layout --lib \
  default_latin_shaping_applies_kerning_on_both_sides_of_a_half_point_threshold -- --nocapture
python -B crates/rocx-layout/tests/fixtures/application-corpus/probe_writer_kerning.py
```

Focused installed Python 3.15.2 and Node/Wasm tests compare the retained
Writer originals' diagnostics with native Rust. Separate tests verify label
placement and full preview bytes for the supported synthetic list control.
The control is not evidence of layout fidelity in an authoring app. The
repository templates' application metadata does not prove Word authorship.

Still missing: an admitted application-authored snapshot and a Microsoft Word
runner with positively identified Word-authored input and captured reference
layout. Writer replay, admission, host parity, and ordinary editor preservation
cannot substitute for those checks.
