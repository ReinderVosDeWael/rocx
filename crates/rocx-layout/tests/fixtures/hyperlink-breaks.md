# Hard line break in a direct body hyperlink (#51)

The plain control has `See Alpha` followed by an ordinary line break and
`Delta now`. The marked control wraps the runs for `Alpha`, the break,
and `Delta` in a direct body hyperlink with an external relationship.
The page-break witness changes only the break type. `After` is a
separate edit target. None of the tests fetches the target.

The plain control verifies that the hard break maps to a scalar endpoint
on the next line of the same sheet. Both marked files remain guarded.
Before admitting the ordinary break, verify one source range
`[4, 15)`, two line-local click regions, unchanged plain geometry,
read-only link text, and preservation of the relationship and markup
in unrelated previews. Page breaks inside hyperlinks stay separate.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_hyperlink_breaks.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-hyperlink-break-*.docx
```
