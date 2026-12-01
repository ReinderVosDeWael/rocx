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

| Fixture | Page to select | Independent ink check |
| --- | --- | --- |
| `physical-direct-run-colors.docx` | Body page with multiple colors | Run ink changes color without moving glyphs. |
| `physical-direct-underlines.docx` | Body page with underlined runs | Underline geometry follows the layout segments; plain runs remain undecorated. |
| `physical-default-page-stories.docx` | Later sheet with inherited margin stories | Verify both margin stories, separate from body ink and hits. |
| `physical-variant-page-stories.docx` | First and even sheets with distinct stories | Verify chosen story text and location; unused variants do not paint. |
| `physical-decimal-lists.docx` | Page with two list instances | Verify labels in the gutter, without adding source text stops. |
| `physical-repeated-table-headers.docx` | Continuation with a repeated leading row | The header paints again without becoming a different source row. |
| `physical-fixed-grid-table.docx` | Table-only page | Cell text is visible; body caret remains absent. |
| `physical-vertical-table-merge.docx` | Page with restart and continuation cells | Do not paint the merged-cell text twice. |
| `physical-direct-footnote.docx` | Page with a note band and body marker | Verify both the raised marker and the note story ink. |
| `physical-inline-png.docx` | Image-only page | Use the package pixels and the declared placement and extent. |
| `physical-inline-jpeg.docx` | JPEG-only page | Preserve the original encoded bytes, declared extent, and decoded edge pixels. |
| `physical-page-borders.docx` | Visible back- and front-ordered edges | Check section-local visibility, solid and dashed ink, and page paint order. |
| `physical-odd-page-section.docx` | Synthesized blank parity page | Keep the physical extent but emit no document ink. |

For each case compare native and Wasm SVG bytes, then independently inspect
ink positions, layer order, or the expected absence of ink. Successful
parity alone cannot catch a layer omitted by both targets. Keep links and
selection overlays out of the SVG; test interaction against the layout
snapshot.
