# Explicit left tab in an external body hyperlink (#51)

The linked control wraps `A`, one standalone `w:tab` run, and `B`
inside a direct external HTTP(S) hyperlink. The paragraph has a single
explicit left tab stop at 640 twips. Unwrapping the link leaves the plain
control's visual text `Go A`, a tab, and `B end`.

The renderer exposes one link region for `[3, 6)`, including the
glyphless tab advance. The two tab caret stops match plain text and
there are no new source positions. The link paragraph is read-only.
An unrelated preview retains tab markup and the link relationship.
Missing or non-left stops reject; this does not qualify default,
aligned, leader, or mixed rich-link tabs.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_hyperlink_tabs.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-hyperlink-tab-*.docx
```
