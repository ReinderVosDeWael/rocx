# Owner-local external links in default headers and footers (#48, #51)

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
The same four variants with `--owner footer` exercise default footers.
Their regions follow the bottom-anchored story rows, not the body text.
The `physical-variant-story-links-*` controls use the same grammar in
first/even header and footer slots. The initial sheets select first,
even, default, then first again. The second section's first header is
local and its first footer inherited. A neighboring text edit pushes
the second section later without changing those owners. The invalid
even-footer control rejects `mailto:`. These links are read-only and
are not activated; richer children and internal destinations stay guarded.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_header_links.py
python3 -B crates/rocx-layout/tests/fixtures/generate_header_links.py --owner footer
python3 -B crates/rocx-layout/tests/fixtures/generate_variant_story_links.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-{header,footer}-links-*.docx
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-variant-story-links-*.docx
```
