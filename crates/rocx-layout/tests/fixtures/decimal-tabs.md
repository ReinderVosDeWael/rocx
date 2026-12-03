# Guarded decimal tabs (#46)

`generate_decimal_tabs.py` uses python-docx to write and reopen a right-tab
control and three variants. Each variant is compared with the decimal
witness at the uncompressed package level:

- `physical-tab-decimal-witness.docx`: right-align both fields at 800 twips.
- `physical-tab-decimal-witness-decimal.docx`: change only the alignment
  to decimal. The two hard rows have different prefix lengths before the
  period (`12.3` and `4.56`).
- `physical-tab-decimal-witness-comma.docx`: change just the explicit
  document decimal symbol to a comma. This is valid DOCX but out of profile.
- `physical-tab-decimal-witness-invalid-field.docx`: change just the first
  field to `1234`. The profile does not guess the no-separator fallback.

Run `python -B crates/rocx-layout/tests/fixtures/generate_decimal_tabs.py` to
verify reproducibility and python-docx readback.

## Independent placement observation

On LibreOffice Writer 25.8.7.3 (`LC_ALL=C.UTF-8`), export the right and
decimal witnesses with `libreoffice --headless --convert-to pdf` (use a
fresh `-env:UserInstallation=file://…` profile). Extract the first page's
glyph origins with `pdftocairo -f 1 -l 1 -svg`, and identify the fields with
`pdftotext -bbox`. The decimal periods share an x origin of 50.017 pt
(authored expectation: 10 pt margin + 40 pt stop); the right-tab control
has period x origins of 40.971 and 34.935 pt, with both fields ending at
50.054 pt in `pdftotext -bbox`. This measures the alignment rule, not
pixel-identical painting, pagination, locale fallback, or Microsoft Word.

## Separator versus process locale

`python -B crates/rocx-layout/tests/fixtures/probe_decimal_tab_writer.py`
repeats extraction in fresh Writer profiles for `C.UTF-8` and `en_DK.utf8`
(both must be installed). It adds a derivative with a comma in both
fields and the comma setting; no checked-in fixture is rewritten.
Writer 25.8.7.3 reported these separator glyph x origins, in points:

| Input | Dot process locale | Comma process locale |
| --- | --- | --- |
| Right-tab control, periods | 40.971 / 34.935 | 40.971 / 34.935 |
| Decimal tab, period setting and periods | 50.017 / 50.017 | 40.971 / 34.935 |
| Decimal tab, comma setting and periods | 50.017 / 50.017 | 40.971 / 34.935 |
| Decimal tab, comma setting and commas | 41.021 / 34.985 | 50.017 / 50.017 |

Writer followed the process locale in these fixtures, not the stored
decimal symbol. Keep rocx's deterministic explicit-period rule. Before
adding a comma profile or a fallback, compare the same inputs with
desktop Word under both regional settings; do not silently consult the
host locale or treat the Writer witness as Word fidelity.
