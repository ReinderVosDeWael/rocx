# Cross-paragraph bookmark destination controls (#51)

The first paragraph contains two direct internal links, `One` and `Two`.
The next two paragraphs contain `ABC` and `DEF`. Bookmark `First` starts
at scalar 1 of `ABC` and ends at scalar 1 of `DEF`; `Second` starts at
scalar 2 of `ABC` and ends at scalar 2 of `DEF`. Their endpoints cross in
source order. The short sheet height places the endpoint paragraphs on
separate sheets in the plain native control. `After` provides an
independent preview edit target.

The plain control removes all bookmark/link wrappers without changing
text. The unmatched control changes only the second end ID. The sized
sectioned opener still rejects both marked packages. Before admitting a
cross-paragraph range, represent both endpoint paragraph identities,
keep link jumps targeted at the start, and verify that selection can
span the two sheets while previews preserve the markers. This witness
does not cover tables, cross-section ranges or comments.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_cross_bookmarks.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-cross-bookmarks*.docx
```
