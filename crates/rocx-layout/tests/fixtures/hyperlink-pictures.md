# Standalone linked picture controls (#51)

The direct hyperlink wraps the only picture run in its paragraph.
It owns two independent relationship references: the enclosing
`w:hyperlink/@r:id` points outside the package and `a:blip/@r:embed`
selects the unchanged embedded BMP. The plain control omits only the
link and its relationship. The mixed witness adds `Caption` inside
the link. No test fetches the target.

The plain control places a 40 × 34 pt drawing on sheet two with no
body caret or hit inside it. The picture-only hyperlink retains its
verified HTTP(S) target as `link_target` on the drawing placement.
The independent media relationship supplies the same original raster.
No scalar link region is emitted and SVG rendering does not consume the
destination. Unrelated previews keep both relationships byte-identical
and preserve the drawing element tree (namespace declarations may move
to the document root). Mixed text and picture links, non-HTTP(S) targets,
internal drawing links, and story-owned links stay guarded.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_hyperlink_pictures.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-hyperlink-picture-*.docx
```
