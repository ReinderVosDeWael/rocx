# Authored continuous footnote numbering (Forgejo #53)

These `python-docx` fixtures differ only in `word/settings.xml`. In body
order, the references name IDs 9 and 2, despite the entries being stored in
the opposite order. `decimal` stacks counters 7 and 8 on the first sheet.
In `lower-roman` and `upper-roman` the second note wraps and flows with its
reference to the second sheet; case changes paint but not page placement.

`overflow` exceeds `u32` at the second counter; `roman-range` exceeds 3999
at the second counter. `wide-marker` has valid decimal counters but the first
body marker cannot fit after its reference text. `restart` explicitly requests
an unsupported per-page restart.

Verify the committed fixtures with
`python3 -B crates/rocx-layout/tests/fixtures/generate_footnote_numbering.py`.
