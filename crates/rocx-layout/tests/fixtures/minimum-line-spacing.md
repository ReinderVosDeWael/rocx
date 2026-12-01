# Minimum paragraph line spacing (#135)

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_minimum_line_spacing.py`
with python-docx 1.2.0 to verify the fixture; add `--generate` to regenerate.

The middle paragraph is `Alpha`, an ordinary line break, then `Beta`.
Its direct `atLeast` line height is 20 pt (1280 layout units), larger
than the pinned 12 pt font row's 894-unit box. `Before` and `Alpha`
fit on the first sheet. `Beta` and `After` are on the second.
The additional space below `Beta` is not a text hit region. Removing
the line minimum moves `Beta` back to the first sheet without rewrapping.
