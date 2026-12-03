# Direct footnotes (#147)

The fixtures contain `Before`, `Ref` with one direct footnote reference,
and `After`. The main document's internal footnotes relationship selects
`word/footnotes.xml`. Note ID `1` begins with a plain marked paragraph.
The long variant changes its text from `Note` to `Alpha Delta`.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_direct_footnotes.py`
with python-docx 1.2.0 to verify the packages; pass `--generate` to recreate
them. The short fixture puts `Before` and `Ref` on the first sheet.
In the long fixture, `Ref` and its note move together to the second sheet.

The #53 `physical-footnote-paragraphs.docx` variant appends an unmarked
`Delta` paragraph to the short note. Its extra note row also moves `Ref` and
the entire band to sheet two, without changing source body markup. The
`-overflow` variant has five plain paragraphs and exceeds the available
story band, so the layout rejects it rather than omitting the remaining ink.
The `physical-footnote-hard-break.docx` variant keeps `Delta` in the
marked paragraph after a `w:br`. It occupies the same two-row band on
sheet two, with both rows belonging to the same note paragraph. All
variants differ from the short package only in `word/footnotes.xml`.
