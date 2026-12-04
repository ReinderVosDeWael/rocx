# Standalone linked picture controls (#51)

The direct hyperlink wraps the only picture run in its paragraph.
It owns two independent relationship references: the enclosing
`w:hyperlink/@r:id` points outside the package and `a:blip/@r:embed`
selects the unchanged embedded BMP. The plain control omits only the
link and its relationship. The mixed witness adds `Caption` inside
the link. No test fetches the target.

The plain control places a 40 × 34 pt drawing on sheet two with no
body caret or hit inside it. Both linked packages remain guarded.
For the first picture-only slice, use the current HTTP(S) relationship
guard independently of image media resolution. Retain the verified
target with the drawing placement, not in scalar text link regions.
The link rectangle is the declared extent. The reference demo can
offer an explicit link action without a text caret or a network request
on document open; the standalone page SVG remains just ink. Preserve
both relationships and the edit policy in unrelated previews. Mixed text
and picture links, internal drawing links, and story-owned links stay
outside this first slice.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_hyperlink_pictures.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-hyperlink-picture-*.docx
```
