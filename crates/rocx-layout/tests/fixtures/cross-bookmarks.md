# Cross-paragraph bookmark destination controls (#51)

The first paragraph contains two direct internal links, `One` and `Two`.
The next two paragraphs contain `ABC` and `DEF`. Bookmark `First` starts
at scalar 1 of `ABC` and ends at scalar 1 of `DEF`; `Second` starts at
scalar 2 of `ABC` and ends at scalar 2 of `DEF`. Their endpoints cross in
source order. The short sheet height places the endpoint paragraphs on
separate sheets in the plain native control. `After` provides an
independent preview edit target.

The plain control removes all bookmark/link wrappers without changing
text. The unmatched control changes only the second end ID and rejects.
The sized sectioned opener reports `end_paragraph` alongside the start
`paragraph` when the endpoint paragraphs differ. Selection spans the two
sheets, but covered paragraphs remain read-only. An unrelated preview
preserves the markers; link jumps still target the start. This witness
does not cover tables, cross-section ranges or comments.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_cross_bookmarks.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-cross-bookmarks*.docx
```
