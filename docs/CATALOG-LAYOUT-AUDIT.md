# Rocx-authored catalog layout audit

This is an admission checkpoint for [Forgejo #57](http://forgejo.home/reinder/rocx/issues/57),
not a layout fidelity result. It covers the 15 files in the public
[all-features catalog](../examples/ALL_FEATURES.md), including the template
and edited variants. It does not change the layout profile.

- **Package identity:** independently author the artifacts in Rust, an
  installed Python wheel, and the installed npm tarball in Node. Compare
  complete DOCX ZIP bytes, not only XML payloads. The ordinary authoring
  catalog check also inspects the artifacts independently with `python-docx`.
- **Cold admission:** open each binding's own bytes in a new sectioned-layout
  session with the pinned 12 pt DejaVu font. Native Rust
  `open_sized_section_pages`, installed Python `open_sized_section_pages`,
  and experimental Wasm `openSizedSectionPages` must each match the exact
  [first-outcome baseline](../crates/rocx-layout/tests/catalog-admission.json).
  The Wasm probe runs in Node, not a browser.
- **Layout qualification:** `not_run` in this report. Opening successfully
  (even with the same page count) is not evidence of equivalent geometry,
  source hits, selection, warm/cold reflow, or exact export. A rejection is
  not evidence about any later guards. The isolated layout fixtures are
  tested separately and do not count toward full catalog support.

The audit produces one JSON report on stdout after checking all three
artifact inventories and all three admission reports. Missing, extra,
byte-different or unexpectedly admitted/rejected artifacts fail the audit.
Expected rejections are successful **inventory** results; pass
`--require-supported` to make any rejection return an unsuccessful exit
status. That flag is only an admission gate, never a layout qualification
gate. Review baseline changes explicitly when a guard changes.

The pinned weighted table and locked-control openers are separate from
this audit. Native probes of the byte-identical header variants now
reach inherited spacing in the weighted table opener; the locked
template reaches inherited script metadata in its dedicated opener.
See [the pinned control record](FORMATTED-CONTROL-CACHE-RECORD.md).
These probes do not change the 15 standard-profile outcomes or count
as cross-host admission.

The native-only replay on the [#173](http://forgejo.home/reinder/rocx/pulls/173)
stack (`e0b80c2`) still matched all 15 expected rejections using freshly
generated Rust packages: seven active grids, five inherited font selections,
two bold table cells through the standard sized opener, and one bold inline
control. This replay did not regenerate the Python or JavaScript catalogs.
A fresh native-only replay at `64b1539d` (the default-tab integration)
again matched the same 15 first rejections. It did not regenerate the
Python or JavaScript catalogs or qualify later guards.

The full replay on [#202](http://forgejo.home/reinder/rocx/pulls/202)
at `9b659851` regenerated all 15 archives in Rust, installed CPython
3.15.2, and the installed npm tarball on Node 26.13.1. All 15 archives
were byte-identical across authoring hosts. Native Rust, the installed
Python layout wheel, and experimental Wasm in Node returned the same
15 expected first rejections. All six audit tests passed. There were
zero admissions, so downstream geometry, hits, selection, warm/cold
and export qualification was not run for those catalogs. Browser
paint parity on isolated fixtures is not catalog layout qualification.

## Earlier baseline (#117)

On `f470652`, all 15 ZIPs matched across Rust, the installed CPython 3.15.2
wheel, and the installed npm package on Node 26.13.1. All three layout
consumers returned the same first diagnostics; none of the 15 packages
opens in the sectioned profile:

| First diagnostic | Packages |
| --- | ---: |
| `section 1: unsupported lineStart` | 7 |
| `styles: unsupported w:spacing in w:pPr` | 5 |
| `body block 1: unsupported w:tblLook attribute w:firstColumn` | 2 |
| `body block 2: inline 1: unsupported inline control property w:lock` | 1 |

See the [landed #117 baseline](http://forgejo.home/reinder/rocx/src/commit/f9071204532677586624553a20393c1827a496f1/crates/rocx-layout/tests/catalog-admission.json)
for its per-variant messages. Do not infer support for later content from
the point where an artifact first rejects.

The six audit tests and the end-to-end checks for strict rejection and
missing inventory passed. Separately, 60 existing native/Wasm fixture parity
cases and the installed Python fixture consumer with native comparison
passed. They do not qualify any of the 15 catalog artifacts.

## Cumulative checkpoint (`ecb2cf8`)

Stable Rust 1.97.1, a freshly installed CPython 3.15.2 wheel, and a freshly
packed and installed npm tarball on Node 26.13.1 independently generated all
15 byte-identical DOCX variants. The built-in catalog readback checks
passed. The files are unmodified outputs of the combined catalog, which
now includes the clean complex `TITLE` example.

Native Rust, the installed layout wheel and experimental Wasm in Node
agreed on every cold admission result: **0 admitted, 15 rejected**.
The unchanged audit caught drift against #117's baseline, returned 0
against the updated baseline, and returned 1 with `--require-supported`.
All six audit tests passed.

| First diagnostic | Catalog variants | Verified markup at the guard |
| --- | --- | --- |
| `section 2: unsupported gridMode` | final, edited, run-text, entry-text, entry-edits, objects, controls | `w:docGrid` with `w:type="lines"`, `w:linePitch="360"`, `w:charSpace="-4096"` ([#47](http://forgejo.home/reinder/rocx/issues/47)) |
| `styles: unsupported w:spacing in w:pPr` | header-source, header-first-shared, header-first-local, footer-even, story-blocks | Document paragraph defaults with `w:after="200"`, `w:line="276"`, `w:lineRule="auto"` ([#44](http://forgejo.home/reinder/rocx/issues/44)) |
| `body block 1: unsupported w:tblLook attribute w:firstColumn` | header-shared, header-local | Direct table look with `w:firstColumn="1"` and `w:val="04A0"`, plus the other look flags ([#50](http://forgejo.home/reinder/rocx/issues/50)) |
| `body block 2: inline 1: expected ordinary unformatted stored text` | template | The `template-control` plain-text control has `w:lock w:val="sdtLocked"` and a stored run with `w:b w:val="1"` ([#54](http://forgejo.home/reinder/rocx/issues/54)) |

The seven main catalog variants now get past the former `lineStart`
rejection, but this does not qualify composed line-number paint. The
template gets past validating the recognized lock property but its stored
run is still outside the unformatted subset. The
[formatted-cache record](FORMATTED-CONTROL-CACHE-RECORD.md) isolates this
rejection and explains the missing bold face and mixed-face layout authority.
The other seven first rejections are unchanged.

The [active lines-grid witness](LINES-GRID-RECORD.md) independently checks
the seven packages' authored context and measures isolated Writer controls.
It does not admit the active grid or qualify the catalog's section geometry.

Separately, all 73 native/Node Wasm fixture parity cases passed. They do not
qualify layout for the catalog's combinations.

## Inert table-look checkpoint (Forgejo #50)

On the `3d412d9` base, both unchanged header transaction variants reproduced
the reported `w:firstColumn` error. Their 4320-twip fixed body tables have
`w:tblLook` (`04A0`, agreeing with the six explicit switches) but no
`w:tblStyle` and no direct `w:tblCellMar`. The relationship-selected settings
contain no table-style override. The only default in the selected styles part
is `TableNormal`: zero indent and cell margins of 0 top/bottom and 108
left/right, with no base or conditional regions. Other table styles in that
part, including styles with first-column effects, are not selected.

After validating the look separately from required direct cell margins, both
variants actually reject `body block 1: expected explicit table-wide cell
margins (w:tblCellMar)`. Native Rust and installed CPython 3.15.2 reproduced
all 15 cold outcomes on the Rust-authored packages; no catalog was admitted,
and the other 13 diagnostics are unchanged. The
direct-margin derivatives (copying `TableNormal`'s margins) both reject
`body block 1: table row 0: expected explicit row properties`. Adding a
direct `w:cantSplit` to each derivative advances to
`body block 1: table row 0: cell 0: run 0: unsupported w:b`. These are
diagnostic probes, not admissions or evidence that the added markup is
equivalent. The isolated controls test the supported no-effect case.

On the combined `f7c7b52` base, native Rust, the installed CPython 3.15.2
wheel, and pinned Node 26.13.1/Wasm reproduced all 15 outcomes on the
Rust-authored packages. This repeated cold admission, not independent
catalog authoring across bindings.

## Default cell margins checkpoint (Forgejo #50)

On exact #150 `eeb5568`, resolve all four cell margins from the
relationship-selected default `TableNormal` only when `w:tblCellMar` is
absent from the table itself. The style must have no base or conditional
formatting; an absent or incomplete source is not a request to invent
insets. A complete direct set still wins. Widths remain explicit and must
agree, and the inherited insets must leave text width in each grid column.
This does not add implicit row properties, split rows with inherited
margins, or bold cell text.

The untouched Rust-authored `header-shared` and `header-local` variants now
first reject `body block 1: table row 0: expected explicit row properties`.
Native Rust, an installed CPython 3.15.2 wheel and Node 26.3.1/Wasm agree
on all 15 outcomes on the Rust-authored packages; none opens. Adding only a
direct `w:cantSplit` to the first row in scratch copies, without inserting
margins, advances both native probes to
`body block 1: table row 0: cell 0: run 0: unsupported w:b`.

The isolated `physical-table-margins-{direct,inherited,override}` fixtures
are not catalog derivatives. They agree on body, grid and cell widths and
show that an explicit 0/108-twip set and the default source give the same
geometry and ink, while a differing direct set moves the cell text. The
preview changes only `word/document.xml`, with the table bytes and selected
style payload intact. All three inputs and the preview pass independent
python-docx readback and Transitional schema/OPC validation.
LibreOffice Writer 25.8.7.3 PDF exports also give identical extracted word
boxes for the direct and inherited pair; the override moves the first cell
word 3.4 pt left and 2 pt down. This is within-Writer equivalence only:
Writer and rocx paginate the fixtures differently.

## Default row-split checkpoint (Forgejo #50)

On exact #152 `d7e0572`, the `cantSplit` rule in ECMA-376 Part 1 is
style-first when the element is omitted: use the effective table style's
setting; when the style hierarchy supplies none, the row **may split**
across pages. Omission is not `cantSplit=true`, and `<w:cantSplit/>` is
true, not omission. The guarded `TableNormal` has no base, conditional
regions, or row properties; no selected table style or settings override
can supply a different value in this profile.

The [independent witness](../crates/rocx-layout/tests/fixtures/probe_default_row_split.py)
uses one fixed-grid row after ordinary text. Its matched controls change
only `w:trPr` or move identical 0/108-twip insets between the direct
table and the effective style. All seven DOCX inputs passed python-docx
readback and Transitional schema/OPC checks. Writer 25.8.7.3 gives
identical extracted word boxes for absent `w:trPr` and explicit
`cantSplit=false`, with either source of insets: A–C on sheet one and D
on sheet two. The `cantSplit=true` control moves all four letters to
sheet two, so this test actually distinguishes the behaviors.

The mixed-size controls show why the existing rocx splitter is not a
general substitute. Writer advances the 8 pt cell by 9.75 pt (versus
14.65 pt in the 12 pt cell) and keeps all four of its lines on sheet one
while the 12 pt cell continues. With explicit false and matching direct
margins, rocx uses shared bands: it stretches the shorter cell and moves
its fourth line to sheet two. The difference is observable in the line
advance as well as the page assignment; it is not just a differing page count or a
direct-vs-inherited margin difference. The equal-size direct split
control does place A–C and D on the same respective sheets as Writer.
Writer is an independent witness, not desktop Word qualification.

Keep the admission guards unchanged, including for rows with no
`w:trPr` and explicit split rows using inherited margins. The next
placement gate is independent cell advances and page-local continuation
with effective margins, or a proven subset in which the shared bands do
not change either cell advance or sheet assignment. Do not extend that
subset to repeated headers, vertical merges, or explicit heights.

Native Rust regenerated and cold-opened all 15 unmodified catalog packages;
all outcomes still match the baseline. Both header transaction variants
really have no `w:trPr` and no direct `w:tblCellMar`, and both first reject
`body block 1: table row 0: expected explicit row properties`. In scratch
copies, adding only `w:cantSplit w:val="0"` to the first row advances both
to `body block 1: table row 0: cell 0: run 0: unsupported w:b`, before
any split layout or inherited-margin decision. Bold remains unsupported;
the originals and the catalog baseline were not changed.
All 19 focused table bridge tests and the native split-row integration
test passed, including the existing repeated-header and vertical-merge guards.

## Uniform default row-split checkpoint (Forgejo #50)

The #153 follow-up retains the distinction between direct keep, direct
split, and omitted row properties. The sectioned profile still rejects
inherited or conditional style row rules. After independent cell wrapping,
layout accepts omission only when all cells use one effective size, the
vertical cell margins are zero, and every cell's measured top, baseline
and bottom match a prefix of the longest cell's contiguous line boxes.
No leading outside those boxes needs to carry into a continuation.
Split-cell layout already requires ink to fit within its own line box.
Taking the maximum advance per band neither shifts a live line nor changes
its cut point within this fixed-grid paginator. No `cantSplit` element is
synthesized. Continuation insets, mixed sizes, and incompatible table
properties still reject. Existing explicit rows keep their prior
profiles, including rejection of explicit `cantSplit=false` with
inherited margins.

The original and extended independent control sets match actual spill
placement for omission and explicit false with equivalent margins (A–C on
sheet one, D on sheet two). Explicit true places the row together on sheet
two. The conditional counterpart changes only the styles part and rejects,
and a differently sized empty run is not hidden by text projection.
The native opener reproduced all 15 catalog outcomes with two diagnostic
changes, not admissions: both unmodified header transaction variants now
first reject `body block 1: table row 0: cell 0: run 0: unsupported w:b`.
The other 13 first rejections are unchanged.

To replay the current controls with `python-docx`, `soffice`,
`pdftotext`, and the local schema bundle:

```sh
(
  set -eu
  scratch=$(mktemp -d /tmp/opencode/rocx-default-row-split.XXXXXXXX)
  trap 'rm -r -- "$scratch"' EXIT
  trap 'exit 1' HUP INT TERM
  export CARGO_TARGET_DIR="$scratch/target" CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0
  export PYTHONDONTWRITEBYTECODE=1
  cargo build --locked -p rocx-layout --example catalog_admission --example next_page_sections
  python crates/rocx-layout/tests/fixtures/probe_default_row_split.py \
    "$scratch/witness" --checked-fixtures verify --writer \
    --native-examples "$CARGO_TARGET_DIR/debug/examples"
  python tools/validate_ooxml.py "$scratch"/witness/*.docx
)
```

## Inherited body spacing checkpoint (#44)

Native Rust regenerated all 15 variants from the `3d412d9` base with the
spacing increment. The five spacing-blocked files were byte-identical to the
existing Rust catalog copies checked read-only. Their body paragraphs select
`Normal`, which has no paragraph-property override: the document default
supplies a 200-twip after-gap and an explicit `276/240` automatic line
advance. In the physical header/footer parts, `Header` and `Footer` are based
on `Normal` and specify tabs, an after-gap of zero, and `240/240` line spacing;
unstyled story paragraphs select `Normal`. These are distinct story layout
paths, not handled by the body increment.

All five now reject at `styles: unsupported inherited run property w:rFonts`
(theme slots in document run defaults). The other ten native diagnostics are
unchanged: **0 admitted, 15 rejected**. This is not evidence that story
formatting, theme fonts, or the remaining default run properties are supported.
The separate repository branded-report template probe also advances to the
same rejection and remains outside the guarded profile.

## Catalog font checkpoint (#45)

On exact #147 `4417bc36`, fresh native sessions rejected each of the same five
unchanged DOCX outputs. These are different first guards, not different font
choices by two engines:

| Rust opener | Cold first rejection for all five |
| --- | --- |
| `open_sized_section_pages` | `styles: unsupported inherited run property w:rFonts` |
| `open_direct_font_section_pages` | `body block 1: duplicate w:footerReference in w:sectPr` |

The second message is a restriction of the named-face profile, not a
duplicate logical slot in the document. The first section carries three
distinct footer slots (`default`, `first`, `even`) and the corresponding
header slots. The named-face bridge checks section markup before styles and
does not admit story variants. All five packages enable even/odd stories
in settings; neither section has `w:titlePg`.

In all five packages, the main-part `styles` relationship selects
`word/styles.xml`. Its `w:docDefaults/w:rPrDefault/w:rPr` contains:

```xml
<w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi"
          w:eastAsiaTheme="minorEastAsia" w:cstheme="minorBidi"/>
<w:sz w:val="22"/>
<w:szCs w:val="22"/>
<w:lang w:val="en-US" w:eastAsia="en-US" w:bidi="ar-SA"/>
```

The styles-with-effects companion repeats those defaults. `Normal` and
`DefaultParagraphFont` add no font. The same defaults reach both body text
paragraphs, the empty section-boundary paragraph and the physical stories:
`Header` and `Footer` are based on `Normal` and mark only empty starter
paragraphs in these files, while the story text is unstyled. None of these
body or story parts has a direct face or character-style override. The
verified `w:t` content is printable ASCII, including the linked text; no
explicit script-routing switches are present. The unused built-in style
declarations are not authority for the rendered text.

The main-part `theme` relationship selects `word/theme/theme1.xml`. Its
minor font's `a:latin/@typeface` is **Cambria**. Its base `a:ea` and `a:cs`
typefaces are empty, and `w:themeFontLang` specifies `en-US` and `ja-JP`.
This identifies the Latin request; it does not qualify routing the other
theme slots. None of the five carries an embedded font. The pinned DejaVu
and Noto-derived test bytes are not Cambria. On the witness host Fontconfig
listed no installed Cambria face and matched Caladea instead. A font-table
entry, caller-supplied name or host substitution is not exact face
identity or run/line metrics evidence.

| Unchanged Rust archive | SHA-256 |
| --- | --- |
| `header-source` | `5c4a6bb8c592e97ca33dac39fa19868cf64934448288dfd618f3cd634a2dec35` |
| `header-first-shared` | `5fcb4917ce81c39b7457903360a11acd2222c1536278ca66ba080b5a231f8bf6` |
| `header-first-local` | `8635f3e0f3bb0635639787acc37ba4b27e6f32b2355fc90eb27c7bf8328fb38b` |
| `footer-even` | `568dfdb8853ed85b9c67537263db4a0d8c9db9d4c9a6fe939bf68781f9f36b74` |
| `story-blocks` | `2d655a4aed5b1c27731c225639fcf42e65ea34bce1b00806050516db0ee2c7ff` |

The five existing docs-download archives matched their Python download
counterparts byte for byte; the catalog was not rebuilt. To replay the
read-only witness against those existing `all_features-rust.*.docx` outputs:

```sh
CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 \
  cargo build --locked -p rocx-layout --example catalog_admission --example direct_font_pages
python3 -B tools/probe_catalog_fonts.py /path/to/catalog-downloads
```

The probe needs `python-docx` and prints the relationship-resolved physical
story references as well as both native diagnostics. It writes no packages.
The current version expects the named-face diagnostic from the latest
checkpoint below.
As separate controls, the checked-in Writer-derived literal DejaVu Sans probe
(`writer-inherited-fonts.docx`) still opens in the named-face section profile
on two pages and rejects `w:rFonts` in the sized profile. The existing
inherited-spacing fixture opens on three pages in the sized profile and
rejects its direct automatic spacing override (`body block 2: expected
explicit positive atLeast line spacing`) in the named-face profile.

No original has a literal Latin face to admit. Even with exact Cambria
bytes, this would require a separate theme resolver and qualification for
composing the selected face with automatic body spacing and the original
physical stories. The `w:szCs` and `w:lang`
defaults are also outside the current inherited-run whitelist; they are
additional source-level gaps, not newly observed first diagnostics. Future
admission must use the same face for line metrics (including empty rows),
scalar hits, warm/cold geometry and font-specific HTML/SVG outlines. This
witness does not publish geometry or paint for any of the five.

## Named primary-face story checkpoint

On exact #149 `a5b6edd`, the raw named-face section guard previously keyed
uniqueness only by element name. The story-aware guard keys by story kind
and variant; two different slots can also point to the same relationship.
A repeated slot is still invalid, whether the two references share an ID
or use different IDs. The named-face section opener now uses the same
effective selector and story paint as the sized opener, but admits only
story paragraphs that resolve to the primary face. Header ink must fit
above the body top and footer ink below the body bottom; each band is
validated before publishing geometry. The test package has three physically
distinct footers in section 0 and an explicit first/even alias in section 1.
Its four sheets select First / Even / Default / First with both stories
present. On the first sheet the body uses an alternate face while the
header uses the primary; an alternate declaration in a dormant footer
still rejects.

The read-only probe replayed the five archives above after the change
and reproduced their SHA-256 values. Native Rust, installed CPython
3.15.2, and Node 26.13.1/Wasm agree: **all five now first reject
`styles: unsupported w:spacing in w:pPr` in the named-face opener**.
This is the document-default `w:after="200"`,
`w:line="276"`, `w:lineRule="auto"` spacing already witnessed in #44. The
named-face profile does not compose that inherited spacing; it checks the
paragraph defaults before the run defaults. The sized profile still first
rejects `styles: unsupported inherited run property w:rFonts`. No font or
style guard was relaxed, and none of the untouched archives published
geometry or paint. Alternate story faces, the original story contents,
inherited automatic spacing in the named-face profile, and theme
resolution remain outside this result.

## Named inherited body spacing checkpoint (#44/#48)

On exact #150 `eeb5568`, the named sectioned opener gains the guarded #147
body spacing cascade. A style-only control verifies natural advances of
894 (primary) and 1046 (alternate) layout units, different automatic row
advances, pagination from three to four sheets, and unchanged header and
footer geometry. A complete direct 1× pair and zero gaps reset the
alternate empty row without changing its face. Active spacing inherited
by a story from document defaults, or by a dormant footer from a selected
style, still rejects. Story tabs and automatic before/after gaps are not
admitted.

Native Rust, installed CPython 3.15.2, and Node 26.13.1/Wasm agree that
the five untouched archives now first reject
`styles: unsupported inherited run property w:szCs` in the named opener.
The run-property whitelist checks presence of unsupported child elements
before validating the attributes of an allowed `w:rFonts` element; this
new first error does not indicate any theme-font support. The sized
opening still first rejects `styles: unsupported inherited run property
w:rFonts`. None of the archives published geometry or paint, and the
five SHA-256 values above are unchanged.

## Named inherited script-size checkpoint (#45)

On exact #152 `d7e0572c`, the sectioned named-face opener retains a valid
inherited `w:szCs` from document defaults or selected paragraph-style
ancestry, but only when each affected paragraph contains printable ASCII.
Ordinary line breaks and empty rows do not select a script; neither a
direct Latin size nor a Latin face override cancels the inherited guard.
The same check runs for every referenced header and footer part, including
variants that the current section settings never paint. Direct sizes for
complex scripts, language-driven behavior, theme fonts, hints and forced
script formatting are not modeled.

The [independent python-docx fixtures](../crates/rocx-layout/tests/fixtures/generate_named_script_size.py)
add a distinct 45 pt complex-script size to either document defaults or
the selected style cascade, changing only `word/styles.xml`. The two
positives match the control's Latin body and story glyphs, empty row
metrics, page geometry, body scalar hits, and exact SVG ink. The four
sheets cover all six first/even/default header and footer slots, one
inherited header and an aliased footer in the second section. A Hebrew
body run and a Hebrew run in a dormant first footer reject, as does direct
`w:cs` in an otherwise ASCII header. An ASCII preview changes only
`word/document.xml`; a non-ASCII edit can be exported as an ordinary
transaction but the resulting file is not eligible for this layout.

LibreOffice Writer 25.8.7.3's PDF extraction produced identical page and
word boxes for the printable-ASCII trio. A scratch control kept the
Hebrew glyph and removed only `w:szCs` from styles: the extracted glyph
box was 12 pt tall without the declaration and 54 pt with it. This is a
property-use witness, not a claim of Word fidelity or matching rocx and
Writer pagination.

The five unchanged archives reproduce the SHA-256 values listed above.
Native Rust, installed Python and Node/Wasm now report
`styles: unsupported inherited run property w:lang` for all five in the
named opener. The whitelist still checks unsupported children before
checking the attributes of `w:rFonts`, so this does not qualify theme
fonts or Cambria metrics. The sized opening still rejects inherited
`w:rFonts`. No catalog publishes geometry or paint. To repeat all three
hosts with the unchanged downloads, pass `--wasm-glue /path/to/rocx.js`
to `tools/probe_catalog_fonts.py` in the environment below.

## Named inherited language checkpoint (#45)

The read-only probe on #154 base `5401c3a` verifies the exact `w:lang` tuple
shown above in both style catalogs of all five inputs, and checks the main
part and every relationship-selected header/footer, including the dormant
first variants. There is no direct language override, forced script or
special script wrap markup. Their `w:t` text is printable ASCII, even
inside richer inlines that the named opener still rejects. There is no
`w:autoHyphenation` setting or custom East Asian line-break settings.
`w:themeFontLang` is a separate theme-selection input, not a run-language
override; the theme is not resolved here.

`w:lang` identifies languages for spell/grammar checking by script. This
engine does not run proofing, show its marks or consult a dictionary.
It does use the explicit active Latin language (`en-US`) with fixed LTR
Latin script in Rustybuzz 0.20.1; its English `ENG` language system can
select localized outlines, advances and clusters. East Asian and bidi
values are inactive only under the existing printable-ASCII and no
forced-script guards. The supported declaration is the exact tuple from
relationship-selected document defaults or selected paragraph-style
ancestry; there is no locale inference or face substitution. Alternate
languages, partial/malformed declarations, direct `w:lang`, and ineligible
script text reject, including in dormant referenced stories.

Wrap policy is unchanged: prefer ASCII spaces, with a safe shaped-cluster
boundary for an overlong word, and no inserted hyphens. Those boundaries
and advances are taken from the localized shape; unsuppressed active
automatic hyphenation still rejects. This is not evidence of matching
Word's default line-break or proofing behavior.

The [independent fixture generator](../crates/rocx-layout/tests/fixtures/generate_named_language.py)
builds a synthetic Latin `locl` face and identical-package controls that
differ only in the style payload. At a 4,608-unit width the untagged
paragraph and header fit on one 3,840-unit row; the explicit tuple selects
a wider English glyph (ID 3 instead of 2) and both layers wrap at scalar
offsets 4 and 8. The body hit/caret shifts by 384 units after the first
letter. Tests also check empty rows, ordinary line breaks, cold and warm
reuse without aliasing the untagged shape, inert story hits, and exact
preview exports. The negative inputs reject active Turkish in a selected
dormant footer style even over English defaults, Hebrew in a dormant
English footer, and active dictionary hyphenation. Replay the fixtures
with `python-docx==1.2.0` and `fonttools==4.63.0`, then run
`cargo test --locked -p rocx-layout
--test inherited_language`; the native/Wasm and installed Python
consumer suites exercise the same fixtures.

The five untouched archives retain the SHA-256 values above. The named
opener now rejects `styles: unsupported w:rFonts attribute w:asciiTheme`
in all five; the sized opener still rejects
`styles: unsupported inherited run property w:rFonts`. They publish no
geometry or paint. This advances the diagnostic only, not theme routing,
Cambria admission or metrics, or support for the original rich stories.

## Named inherited minor-Latin theme checkpoint (#45)

On exact #158 `044eee8`, the named sectioned opener accepts the inherited
`minorHAnsi`/`minorHAnsi`/`minorEastAsia`/`minorBidi` font tuple in the
relationship-selected Word style cascade, for printable ASCII only.
The main part must select one internal DrawingML theme of the expected
content type; a conventional but orphaned part is not authority. Read
the literal `a:themeElements/a:fontScheme/a:minorFont/a:latin/@typeface`
only. Empty base non-Latin slots and the absent or witnessed `en-US`/
`ja-JP` `w:themeFontLang` do not route ASCII to a supplemental font.
Reject direct theme requests, hints, incomplete or other tuples,
inherited literal/theme conflicts, theme overrides, embedded fonts and
unsupported markup. All referenced margin stories, including dormant
variants, retain their primary-face restriction.

A catalog alias is not enough: the literal name must equal a slot label
and the supplied index-zero static, regular face must have matching
Unicode family metadata. Conflicting Unicode typographic or WWS family
records and Windows Symbol cmap remapping reject. This verifies the caller's
bytes against the package claim, not the provenance of an arbitrary font file. There is no
embedded, system or inferred font fallback.

The [independent generator](../crates/rocx-layout/tests/fixtures/generate_named_theme.py)
uses `python-docx` and the existing synthetic `EnglishWitness.ttf`. The
nonconventional selected part contains that exact family; a conventional
orphan supplies Cambria and the selected major font is also a decoy.
The literal-face control and both inherited declarations agree on body
and header shape, wraps, empty row and hard-break metrics, caret hits and
cache reuse. A body-only control can use the same exact bytes as slot
one without shifting geometry; a themed story cannot. Missing theme,
unsupported typeface, a non-ASCII dormant footer and mislabeled bytes
do not return geometry. Previews retain the original theme and style
payloads and revalidate on reopen.

Run `cargo test --locked -p rocx-layout --test inherited_theme` for the
native witness. The installed Python and Node/Wasm consumers compare
geometry, diagnostics and complete preview bytes; Wasm also compares SVG
ink. The eight fixture inputs and the default-theme preview pass the
independent Transitional schema and OPC checks.

All five untouched archives still reject before geometry or paint.
With their original SHA-256 values, the named opener now reaches `body
block 0: unknown theme font "Cambria"`; relabeling the supplied DejaVu
bytes as Cambria reaches `body block 0: supplied font bytes do not verify
theme family "Cambria"`. The sized opener is unchanged. This is evidence
of theme lookup and refusal, not qualification of real Cambria or the
original rich story content.

## Reproduce

Use the versions in `.python-version` and `.nvmrc`, stable Rust with
`wasm32-unknown-unknown`, `uv`, npm, and the matching `wasm-bindgen` CLI
(see [`install_wasm_bindgen.sh`](../tools/ci/install_wasm_bindgen.sh)). From
the checkout root, run in Bash. This candidate audit uses one cleaned
scratch area; it is not the separate packed release provenance check.

```bash
(
  set -euo pipefail
  root=$PWD
  scratch=$(mktemp -d "${TMPDIR:-/tmp/opencode}/rocx-catalog.XXXXXXXX")
  trap 'rm -rf -- "$scratch"' EXIT
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
  export CARGO_TARGET_DIR="$scratch/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
  export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
  export PYTHONDONTWRITEBYTECODE=1
  test "$(node --version)" = "v$(cat .nvmrc)"
  uv venv --python "$(cat .python-version)" "$scratch/venv"
  python="$scratch/venv/bin/python"
  maturin=(uvx --python "$(cat .python-version)" --from maturin==1.16.0 maturin)
  "${maturin[@]}" build --locked --compatibility off --out "$scratch/wheel" -i "$python"
  (cd crates/rocx-layout && "${maturin[@]}" build --locked --compatibility off \
      --out "$scratch/wheel" -i "$python")
  uv pip install --python "$python" "$scratch/wheel/"*.whl 'python-docx==1.2.0'

  mkdir "$scratch/tree" "$scratch/node" "$scratch/npm"
  # Stage package inputs from this checkout without its ignored build output.
  git ls-files -z LICENSE README.md crates/rocx-core examples/javascript javascript \
    | tar --null -T - -cf - | tar -xf - -C "$scratch/tree"
  # npm prepack selects javascript/target explicitly; keep it in the same scratch.
  mkdir -p "$CARGO_TARGET_DIR"
  ln -s "$CARGO_TARGET_DIR" "$scratch/tree/javascript/target"
  (cd "$scratch/tree/javascript" && npm pack --pack-destination "$scratch/npm")
  cp -R examples/javascript/{author.mjs,catalog-node.mjs,catalog.mjs,catalog} "$scratch/node/"
  (
    cd "$scratch/node"
    printf '{"private":true}\n' > package.json
    npm install --engine-strict --ignore-scripts --offline --no-audit --no-fund \
      --no-save "$scratch/npm/"*.tgz
    node catalog-node.mjs "$root/crates/rocx-core/tests/fixtures/images" "$scratch/js"
  )
  "$python" tools/check_examples.py --output-dir "$scratch/native" --javascript-dir "$scratch/js"

  cargo build --locked -p rocx-layout --example catalog_admission
  cargo build --locked --release --manifest-path javascript/experimental-layout/Cargo.toml \
    --target wasm32-unknown-unknown
  wasm-bindgen --target web --out-dir "$scratch/layout" --out-name rocx \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/rocx_js_experimental_layout.wasm"
  printf '{"type":"module"}\n' > "$scratch/layout/package.json"
  "$python" tools/test_catalog_layout.py
  "$python" tools/check_catalog_layout.py "$scratch/native" "$scratch/js" \
    "$CARGO_TARGET_DIR/debug/examples/catalog_admission" "$scratch/layout/rocx.js"
)
```

The remaining #57 gates are to admit the catalog's supported combinations,
check source-read-only versus editable content, compare geometry and
hits/selection, verify warm/cold reflow and exact cross-host exports with
independent readback, exercise layout in browser Wasm, render representative
pages, and measure cold open, edit latency and cache memory. The
[real-document corpus](LAYOUT-PLAN.md) is a separate gate.
