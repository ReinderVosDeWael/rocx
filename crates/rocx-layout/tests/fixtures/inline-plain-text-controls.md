# Inline plain-text controls (#145) and drop-down selections (#54)

The first paragraph contains `See `, an unbound inline `w:sdt`
with explicit plain-text type and stored text `Alpha Delta`, then
` now`. The alternate changes only the control tag. The stored text
selects across two rows, but the paragraph has no layout preview
edits. The following `After` paragraph is an ordinary edit target.

The drop-down uses the authored `w:dropDownList/@w:lastValue` and
`w:listItem` attributes. The selected value `selected` differs from the
display label `Alpha Delta`; the label matches the single cached text run.
Its alternate changes only an unselected label and does not affect layout.
The stale variant changes only the cache and must be rejected, not repaired.
An edit to `After` must retain the control and every non-main package payload.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_inline_plain_text_controls.py`
with python-docx 1.2.0 to verify the packages; pass `--generate` to recreate them.
The three drop-down packages pass the Transitional schema/OPC validator;
the stale variant fails the layout profile's consistency check, not the schema.
