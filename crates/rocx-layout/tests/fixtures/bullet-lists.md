# Direct literal bullet lists (Forgejo #49)

`physical-bullet-lists.docx` differs from `physical-decimal-lists.docx`
only in `word/numbering.xml`: `bullet` replaces `decimal`, `•` (U+2022)
replaces `%1.`, and `left` replaces the legacy `num` tab at 600 twips.
The Rust, Python, and JavaScript authoring catalogs all use that literal
bullet. Their minimal declaration has no explicit gutter; this fixture
adds the required indent, tab suffix, and left alignment. A separate Rust
test verifies the same geometry with a public `NumberingLevel` authoring
edit.

LibreOffice Writer 25.8.7.3 headless PDF export plus `pdftotext -bbox-layout`
reported five `•` labels at the same x and y origins as the decimal labels
and identical bounding boxes for all body words, including both lines of
paragraph 3. This comparison is between Writer exports, not an assertion
of pixel equivalence between Writer and rocx.

With `python-docx` 1.2.0, use
`python -B crates/rocx-layout/tests/fixtures/generate_bullet_lists.py`
to verify the checked-in package and its decimal counterpart. Pass
`--generate` to regenerate the bullet fixture.
