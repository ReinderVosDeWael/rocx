# Hard line break in a direct body hyperlink (#51)

The plain control has `See Alpha` followed by an ordinary line break and
`Delta now`. The marked control wraps the runs for `Alpha`, the break,
and `Delta` in a direct body hyperlink with an external relationship.
The page-break witness changes only the break type. `After` is a
separate edit target. None of the tests fetches the target.

The plain control verifies that the hard break maps to a scalar endpoint
on the next line of the same sheet. The ordinary linked break yields one
source range `[4, 15)` and two line-local regions with unchanged body
geometry. The linked paragraph is read-only; unrelated previews preserve
the link relationship and markup. Page breaks inside hyperlinks reject.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_hyperlink_breaks.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-hyperlink-break-*.docx
```
