# Direct left tabs (#140)

The first body paragraph is `A<TAB>B<LF>C<TAB>D`. The two direct tabs
occupy scalar ranges `[1, 2)` and `[5, 6)`. In the original fixture they
advance to 400 twips from the text origin; the alternate uses 500
twips. The second paragraph, `After`, is a plain preview edit target.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_direct_left_tabs.py`
with python-docx 1.2.0 to verify both packages; pass `--generate` to
recreate them. The only package content difference is the stop position.
