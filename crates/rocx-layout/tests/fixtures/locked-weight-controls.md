# Pinned locked inline control (#54)

`physical-locked-weight-{regular,off,bold,narrow}.docx` are independent
python-docx fixtures. Regular and off have the same shape and page geometry;
off adds only `<w:rPr><w:b w:val="off"/></w:rPr>` inside the cache run.
Bold changes only that weight; narrow differs from bold by one twip of
usable width. The Book and Bold resources are the independently derived
[DejaVu Sans subsets](../fonts/README.md), not platform font matches.

At 12 pt the regular row advances 4515 units. The bold control fits at
4669 units, then wraps after scalar offset 8 at 4666 units. The cache
is `[4, 7)` and the bold `fi` has an interior caret at offset 6; the
following regular `After` starts in the same page on the wide sample.
The shared painter uses different outlines for glyph ID 34 in each
face and decodes both in Firefox. Plain and explicitly false control
weight share the cache; changing the weight does not reuse the old
wrap even when physical row boxes are equal.

Use Rust/Python `with_weight_pair` and `open_weight_pair_section_pages`,
or JavaScript `withWeightPair` and `openWeightPairSectionPages`.
The native reference (`cargo run -p rocx-layout --example locked_weight_control`)
is compared by the installed Python and checkout Wasm parity suites.
The standalone Firefox renderer suite compares exact SVG and verifies
decoded ink and a source hit inside the cache.

Regenerate or check with:

```sh
uv run --offline --no-project --with python-docx==1.2.0 python -B \
  crates/rocx-layout/tests/fixtures/generate_weight_pair_controls.py
```

Pass `--preview` with the wide bold input's neighboring `Af!ter` preview
to check that only the main payload changed, and that `w:sdt` and the
rest of the body remained byte-exact (the XML declaration and root
namespace bindings may be normalized). This is not a claim that the
unchanged Cambria template or any table admits mixed weights.

`generate_locked_final_text.py` reproduces six terminal-cache packages.
The matched plain and tracked paragraphs both display `Lead new`.
The tracked version wraps `new` as a direct insertion and stores
`obsolete` as a deletion. It preserves that markup when the following
paragraph is edited and refuses changes to the displayed revision
paragraph itself. The `moved-text` fixture instead stores a matched pair
with the same text before and after `Lead `. Only the destination paints,
and both original move ranges survive a neighboring edit. This does not
qualify mixed inline controls and revisions in one paragraph.
`spaced-text` adds only the catalog's automatic 276/240 line multiplier
and 200-twip after gap to the document defaults of `moved-text`. Compare
the same glyphs and hit-box heights with changed physical placement.
`metadata-text` adds only a document-default `w:szCs` of 40 half-points to
`spaced-text`. The strictly ASCII input still uses the 12 pt Latin size
and must reuse the same geometry. Direct script forcing remains rejected.
`english-text` adds only the catalog's exact English Latin language
declaration to `metadata-text`. The first open takes a new shaping-cache
key; warm and fresh English opens agree on geometry and hits.
`generate_locked_minor_theme.py` creates two controls that differ only in
the related theme's minor Latin family. The `theme-text` control selects
the same pinned DejaVu pair and matches the literal control. The
`theme-wrong-face` control requests Cambria and rejects without fallback.
