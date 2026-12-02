# Complex metadata and locked page field caches (Forgejo #52)

`physical-stored-metadata-field.docx` and its `-alt` and `-page` variants
are generated independently with `python-docx`. They differ only in the
instruction token (`AUTHOR`, `TITLE`, `PAGE`). The first paragraph contains
`See `, a direct complex field with cached runs `Alpha ` and `Delta`,
then ` now`. The package's title and author are intentionally different
from the displayed cache. The next paragraph is ordinary text (`After`).

The first two variants display the same scalar text and reuse pages
without reading core properties or evaluating the instruction. The
unlocked `PAGE` variant is rejected by the layout profile. The
`physical-locked-page-field{,-alt}.docx` pair explicitly locks bare `PAGE`
and `NUMPAGES`: both display the same text as the metadata fixtures, not
their page number or count. After inserting `!`
in the next paragraph, independent Python readback checks `Af!ter`,
unchanged field paragraph markup, and unchanged non-main ZIP payloads.

To verify fixture reproducibility and Transitional OOXML/OPC validity:

```sh
python -B crates/rocx-layout/tests/fixtures/generate_stored_metadata_fields.py
python -B tools/validate_ooxml.py --schema-dir "$ROCX_SCHEMA_DIR" \
  crates/rocx-layout/tests/fixtures/physical-stored-metadata-field*.docx \
  crates/rocx-layout/tests/fixtures/physical-locked-page-field*.docx
```
