# Renderer layer qualification

Use the existing sectioned-layout fixtures under
[`crates/rocx-layout/tests/fixtures/`](../crates/rocx-layout/tests/fixtures/).
Select pages by the listed layout property, not by a hard-coded page index.
These are test inputs for [#65](http://forgejo.home/reinder/rocx/issues/65).
Native and Wasm agree on body color and underline ink. The demo uses Rust SVG
for those fixtures and the reference painter for rich sources whose full ink
is not yet supported.
The guarded solid and dashed page border fixture also uses Rust SVG.
Firefox checks decoded pixels on both decorated sheets and verifies
that clicking border ink does not create a body caret.
The PNG and JPEG fixtures use Rust SVG at their declared extents.
Firefox checks original media bytes and pixels in the presented image,
including the sides that would be blank under aspect-ratio letterboxing.
The shared painter emits only the header and footer selected by layout,
including inherited variants, and emits no story ink on parity blanks.
The demo presents those sheets through shared SVG. Firefox checks the
decoded margins and parity blank, and clicks visible margin ink to
confirm it cannot create a body caret.
The shared painter also draws qualified generated list labels at the
first body baseline. They do not create editable source offsets. The
browser list fixture uses shared SVG; Firefox verifies decoded gutter
ink, body selection, and no body caret when clicking the label.
The shared painter emits raised footnote markers and laid-out note rows.
The demo uses shared SVG for the single and stacked note fixtures.
Firefox checks decoded body marker and note ink, verifies note order,
and confirms that clicks on either generated layer create no body caret.
The shared painter draws fixed-grid table cells after list labels and before
images, without adding body text stops. The standalone Firefox consumer
qualifies table SVG across six scenes. The demo uses it for the five table
fixtures it opens, and its Firefox smoke checks decoded cell ink, viewport
eviction and repaint, and body-only pointer hits.
Supported hyperlink text uses shared body ink without embedding targets
or link markings in the SVG. The demo opts in the wrapped direct-link
fixture and keeps its reference cyan rectangles as an inert layer below
glyphs, selection, and caret. Only rectangle geometry is copied to the
view; clicks and drags remain body interactions and do not navigate.

| Fixture | Page to select | Independent ink check |
| --- | --- | --- |
| `physical-direct-run-colors.docx` | Body page with multiple colors | Run ink changes color without moving glyphs. |
| `physical-direct-underlines.docx` | Body page with underlined runs | Underline geometry follows the layout segments; plain runs remain undecorated. |
| `physical-default-page-stories.docx` | Later sheet with inherited margin stories | Verify both margin stories, separate from body ink and hits. |
| `physical-variant-page-stories.docx` | First and even sheets with distinct stories | Verify chosen story text and location; unused variants do not paint. |
| `physical-colored-page-stories.docx` | First, even, default, and inherited first sheets | Decode the authored RGB in selected story rows only; preserve the default-black footer run and keep the story ink inert. |
| `physical-decimal-lists.docx` | Page with two list instances | Verify label ink at first-row baselines, a white continuation gutter, and an inert gutter hit beside a valid body start. |
| `physical-repeated-table-headers.docx` | Continuation with a repeated leading row | The header paints again without becoming a different source row. |
| `physical-fixed-grid-table.docx` | Table-only page | Cell text is visible; body caret remains absent. |
| `physical-horizontal-table-span.docx` | Page with a cell spanning both columns | A single line paints across the original column seam. |
| `physical-vertical-table-merge.docx` | Page with restart and continuation cells | Do not paint the merged-cell text twice. |
| `physical-table-row-fragments.docx` | Both sheets of a split row | Placed lines paint on each sheet; the exhausted cell stays white. |
| `physical-renderer-table-layers.docx` | Sheet with the table and original PNG | Restart text and PNG paint together; an all-continuation row adds no ink or height. |
| `physical-direct-hyperlink{,-alternate}.docx` | Sheet with the wrapped link | Both fragments contain body ink; the target-only change produces identical SVG. In the demo, both fragments keep their inert cyan markings. |
| `physical-direct-footnote.docx` | Page with a note band and body marker | Verify both the raised marker and the note story ink. |
| `physical-inline-png.docx` | Image-only page | Use the package pixels and the declared placement and extent. |
| `physical-inline-jpeg.docx` | JPEG-only page | Preserve the original encoded bytes, declared extent, and decoded edge pixels. |
| `physical-page-borders.docx` | Visible back- and front-ordered edges | Check section-local visibility, solid and dashed ink, and page paint order. |
| `physical-odd-page-section.docx` | Synthesized blank parity page | Keep the physical extent but emit no document ink. |

For each case compare native and Wasm SVG bytes, then independently inspect
ink positions, layer order, or the expected absence of ink. Successful
parity alone cannot catch a layer omitted by both targets. Keep link targets,
link markings, and selection overlays out of the SVG; test interaction
against the layout snapshot.

## Cross-target consumer check (#67)

The native entry point is
[`PagePainter::paint_page_svg`](../crates/rocx-render/README.md), with a
`paint_page` example that writes an SVG to stdout. The browser entry point is
[`ExperimentalLayoutSession.paintPageSvg`](../javascript/experimental-layout/README.md),
declared in the generated `pkg/rocx.d.ts`; its physical page types are
[documented in the adapter](../javascript/experimental-layout/page.d.ts).

Run the standalone HTTP consumer from the checkout with the Wasm Rust target,
the matching `wasm-bindgen` CLI, Python 3, Firefox, and `geckodriver`:

```sh
CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0 \
  python3 -B tools/check_renderer_consumer.py
```

Set `FIREFOX_BIN` if WebDriver cannot find the intended Firefox. The command
builds the native oracle and Wasm in a clean, automatically removed target by
default. Set `CARGO_TARGET_DIR` only when reusing a scratch target owned by this
qualification run, not another worktree's build output.

The consumer uses real Wasm imports and Firefox SVG decoding without the demo
or its fallback painter. It compares SVG bytes, page count, section metrics,
body row placement, selected margin stories and list label geometry, table
fragment and cell geometry, link metadata, and parity flags. It checks body-only
hits, carets and selection in the table and link fixtures, and exact renderer
errors for a missing page and a foreign snapshot, followed by a successful
retry. Canvas probes check fixture colors, underlines, inherited margin stories
and authored story RGB, border visibility, stretched PNG/JPEG, a column rule,
list gutters, stacked/spilled note ink, opaque white parity sheets, and
cell-line ink in the fixed-grid table scenes. Decoded margin and list label ink
must not resolve to a body hit. Both wrapped link fragments must also have glyph
pixels and no demo marking. The probes check regions rather than pinning
browser antialiasing across versions.

Run the adapter's [native/Node Wasm layout and edit/export check](../javascript/experimental-layout/README.md)
separately: its `test.mjs` compares complete DOCX preview and working-export
bytes, not renderer output. Keep Firefox demo integration and interaction
qualification separate as well. This check covers table paint without the
demo route. Integrated presentation on the #65/#66 candidate remains a
separate gate, as does selecting a production native raster adapter.
