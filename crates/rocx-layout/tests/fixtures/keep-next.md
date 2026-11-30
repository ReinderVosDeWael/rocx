# Physical keep-with-next fixture (#111)

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_keep_next.py`
in an environment with python-docx 1.2.0 to verify the checked-in bytes,
or add `--generate` to regenerate them. The script reopens the fixture
with python-docx and checks the raw paragraph properties separately.

One 1600 × 1250 twip page with 200-twip margins holds three rows of
12 pt text using the pinned test font. The four plain body paragraphs
are `First`, `Second`, `Lead`, and `Tail`. Only `Lead` has active
`keepNext`; `Tail` has an explicit false value. The expected layout puts
`First` and `Second` on sheet 0 and `Lead` and `Tail` on sheet 1.

Replacing `Tail` with `Alpha Delta Alpha Delta` makes the pair taller
than a fresh sheet. `Lead` then falls back to ordinary flow on sheet 0,
even though the edited paragraph starts on sheet 1. Restoring the
shorter text must recompose sheet 0 as well as the edited sheet.
