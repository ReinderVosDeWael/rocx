# Owner-local external links in default headers (#48, #51)

Two section-local headers contain the same text `Alpha Delta`.
Each part uses `rId1` for a different external HTTP(S) relationship.
The inherited variant retains the first header's relationship through
the second section instead. The plain control retains both separate
header owners but removes the link wrappers and their relationships.
No test opens or fetches either destination.

The plain control verifies that sheets one and two select `header1.xml`,
sheet three selects `header2.xml`, and none of the story ink has a body
hit. Both linked packages are currently guarded. Before admitting them,
resolve the external target relative to the selected story part and
report story-local read-only regions without taking over body positions
or following targets. Preserve part-local relationship bytes on previews.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_header_links.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-header-links-*.docx
```
