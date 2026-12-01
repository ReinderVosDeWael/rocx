# Equal-width column rollover

The independent `physical-equal-columns.docx` has two equal columns,
an explicit 120-twip gap and five ordinary 12 pt paragraphs. The body
fits two lines in each column. `C` starts the second column and `E`
starts the next sheet. Inserting ` A A` after `A` makes the first
paragraph wrap and moves both rollovers. The gutter and the empty
right column of the last sheet do not yield a body hit.

`physical-equal-columns-separator.docx` sets only `w:cols/@w:sep` to `1`.
It adds a non-interactive rule centered in the gutter. The first sheet's
rule reaches the body bottom; the final sheet's rule stops at the bottom
of its only row. Verify both
packages with `python -B generate_equal_columns.py`; pass `--generate`
to regenerate them with python-docx.
