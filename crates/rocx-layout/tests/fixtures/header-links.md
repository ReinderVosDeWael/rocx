# Owner-local external links in default headers (#48, #51)

Two section-local headers contain the same text `Alpha Delta`.
Each part uses `rId1` for a different external HTTP(S) relationship.
The inherited variant retains the first header's relationship through
the second section instead. The plain control retains both separate
header owners but removes the link wrappers and their relationships.
No test opens or fetches either destination.

The plain control verifies that sheets one and two select `header1.xml`,
sheet three selects `header2.xml`, and none of the story ink has a body
hit. Both linked packages are currently guarded. For a guarded first
slice, flatten ordinary wrapped text into the normal story projection,
but retain the link's range in its original story paragraph. Resolve
relative to the selected part, never a document-wide ID cache. Store
page-local rectangle coordinates without a sheet number in reusable
story geometry, since multiple sheets may share the same header object.
Use the existing cluster-boundary checks, keep links out of `page_links`
and body hits, and preserve the headers and relationships byte-for-byte
under ordinary body previews. The SVG need not embed a destination.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_header_links.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-header-links-*.docx
```
