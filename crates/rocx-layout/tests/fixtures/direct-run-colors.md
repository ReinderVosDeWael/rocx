# Direct run color fixtures (#125)

`physical-direct-run-colors.docx` and `physical-direct-run-colors-alternate.docx`
are independent python-docx fixtures, not rocx output. Both use the guarded
keep-with-next base document: a 1600 × 1250 twip page, 200-twip margins, no
gutter, no `w:docDefaults`, and Normal with a 12 pt size and no other run
properties. The narrow body lets the first paragraph wrap naturally; there
are no explicit line breaks.

| Body slot | Run text (spaces significant) | Original RGB | Alternate RGB |
| --- | --- | --- | --- |
| 0 | `Alpha ` | `C02030` | `A03050` |
| 0 | `Delta` | `2050B0` | `3070C0` |
| 0 | ` tail` | None | None |
| 1 | `After` | None | None |

In slot 0, the colored scalar intervals are `[0, 6)` and `[6, 11)`;
`[11, 16)` has no color override. Slot 1 is a plain editable paragraph.
The two `w:color/@w:val` values are the only package payload differences.

Verify byte-for-byte regeneration, python-docx readback, exact XML run
properties, and package payload equivalence with python-docx 1.2.0:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_direct_run_colors.py
```

Add `--generate` to rewrite the fixtures. Validate both packages with the
repository's cached ECMA-376 schemas:

```sh
python3 -B tools/validate_ooxml.py --schema-dir "$ROCX_SCHEMA_DIR" \
  crates/rocx-layout/tests/fixtures/physical-direct-run-colors.docx \
  crates/rocx-layout/tests/fixtures/physical-direct-run-colors-alternate.docx
```
