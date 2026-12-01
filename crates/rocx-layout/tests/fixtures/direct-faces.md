# Direct face fixtures (#159)

These independent python-docx packages use the guarded keep-with-next base:
one 1600 x 1250 twip section, 200-twip margins, no gutter or `w:docDefaults`,
and Normal at 12 pt. All text is ASCII and each paragraph contains one run.
There are no direct font size overrides.

| Paragraph | Text | Original direct face | Alternate direct face |
| --- | --- | --- | --- |
| 0 | `Shared word` | none | none |
| 1 | `Shared word` | `Layout Primary` | `Layout Alternate` |
| 2 | `Shared word` | `Layout Alternate` | `Layout Alternate` |

The synthetic family names are caller catalog keys, not installed font
dependencies. Direct `w:rFonts` has equal `w:ascii` and `w:hAnsi`; there are
no other run properties. The second paragraph's font declaration is the only
package payload difference. Repeated text across assignments probes face-aware
shape keys. No exact wrapping or pagination breakpoint is assumed: it depends
on the caller-provided faces.

Verify independent readback, exact XML and deterministic ZIP regeneration:

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_direct_faces.py
```

Use `--generate` to regenerate. Validate schema and OPC using cached schemas:

```sh
python3 -B tools/validate_ooxml.py --schema-dir "$ROCX_SCHEMA_DIR" \
  crates/rocx-layout/tests/fixtures/physical-direct-faces.docx \
  crates/rocx-layout/tests/fixtures/physical-direct-faces-alt.docx
```
