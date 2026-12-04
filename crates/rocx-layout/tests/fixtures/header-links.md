# Owner-local external links in default headers (#48, #51)

Two section-local headers contain the same text `Alpha Delta`.
Each part uses `rId1` for a different external HTTP(S) relationship.
The inherited variant retains the first header's relationship through
the second section instead. The plain control retains both separate
header owners but removes the link wrappers and their relationships.
No test opens or fetches either destination.

The plain control verifies that sheets one and two select `header1.xml`,
sheet three selects `header2.xml`, and none of the story ink has a body
hit. The linked controls preserve that ink. Their read-only `links`
regions are relative to the selected story paragraph, and the targets
are relative to the selected story part. Multiple sheets can share one
story object, so the rectangle has page-local coordinates but no sheet
number. Regions stay outside `page_links` and body hit testing. Unrelated
body previews preserve headers and their relationships byte-for-byte.
The `non-http` control rejects the second owner's non-HTTP(S) target.
This slice does not activate destinations or admit footer or rich links.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_header_links.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-header-links-*.docx
```
