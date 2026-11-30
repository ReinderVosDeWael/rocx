# Horizontal fixed-grid span fixture (#117)

Regenerate with `python3 -B crates/rocx-layout/tests/fixtures/generate_horizontal_table_span.py --generate`
in an environment with python-docx 1.2.0, or omit `--generate` to verify
the saved bytes and raw OOXML. The generator starts from the independent
fixed-grid fixture and uses python-docx's horizontal merge operation.

Row 0 has a single physical cell spanning both 800-twip columns, with
an explicit width of 1600 twips. `Alpha Delta` wraps at neither the
column seam nor the narrower pre-merge width. Row 1 still has two
ordinary cells. The shorter first row fits after `Before`, removing
the previous table-only sheet. `After` stays at body slot 2.
