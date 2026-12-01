# Direct center and right tabs (#46)

These independent `python-docx` fixtures contain two hard rows with two
selectable tabs each and an unrelated, editable following paragraph.

- `physical-aligned-tabs.docx`: center the first field at 360 twips;
  right-align the second field at 900 twips.
- `physical-aligned-tabs-alt.docx`: change just the first stop's alignment to right.
- `physical-aligned-tabs-overlap.docx`: move just the first (center) stop to
  200 twips. The field would overlap the prefix text, so the opener rejects it.

Run `python -B crates/rocx-layout/tests/fixtures/generate_aligned_tabs.py`
from the repository root to verify part-level differences and reproducible
bytes. Pass `--generate` to regenerate the samples.
