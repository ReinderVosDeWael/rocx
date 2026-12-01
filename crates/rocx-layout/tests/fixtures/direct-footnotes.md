# Direct footnotes (#147)

Both fixtures contain `Before`, `Ref` with one direct footnote reference,
and `After`. The main document's internal footnotes relationship selects
`word/footnotes.xml`. Note ID `1` contains a plain paragraph beginning
with its note marker. The alternate changes only that note part's text
from `Note` to `Alpha Delta`.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_direct_footnotes.py`
with python-docx 1.2.0 to verify the pair; pass `--generate` to recreate
it. The short fixture puts `Before` and `Ref` on the first sheet.
In the long fixture, `Ref` and its note move together to the second sheet.
