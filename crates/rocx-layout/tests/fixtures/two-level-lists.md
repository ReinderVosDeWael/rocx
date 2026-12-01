# Two-level decimal list fixtures (#156)

These independent python-docx fixtures use the guarded decimal-list base:
a 2200 × 4400 twip page with 200-twip margins and 12 pt default text.
Both levels use decimal labels, tab suffixes, explicit numbering tabs at
their left indents (720 and 1440 twips), and 600-twip hanging indents.
The multilevel abstract definition has no explicit `lvlRestart` or overrides.
Concrete instances 7 and 8 maintain independent counters.

| Body text | Instance | Level | Base label | Alternate label |
| --- | --- | --- | --- | --- |
| Alpha | 7 | 0 | 2. | 2. |
| Child | 7 | 1 | 2.3. | 2.4. |
| Plain | — | — | — | — |
| Other | 8 | 0 | 2. | 2. |
| Branch | 8 | 1 | 2.3. | 2.4. |
| Nested | 7 | 1 | 2.4. | 2.5. |
| Next | 7 | 0 | 3. | 3. |
| Again | 7 | 1 | 3.3. | 3.4. |

The only package payload change is level 1's start, from 3 to 4.
Regenerate with `--generate`; verify reproducibility and independent readback:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_two_level_lists.py
python3 -B tools/validate_ooxml.py --schema-dir "$ROCX_SCHEMA_DIR" \
  crates/rocx-layout/tests/fixtures/physical-two-level-lists.docx \
  crates/rocx-layout/tests/fixtures/physical-two-level-lists-alt.docx
```
