# Renderer layer qualification

Use the existing sectioned-layout fixtures under
[`crates/rocx-layout/tests/fixtures/`](../crates/rocx-layout/tests/fixtures/).
Select pages by the listed layout property, not by a hard-coded page index.
These are test inputs for [#65](http://forgejo.home/reinder/rocx/issues/65);
the SVG renderer is not yet qualified for these layers.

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
| `physical-odd-page-section.docx` | Synthesized blank parity page | Keep the physical extent but emit no document ink. |

For each case compare native and Wasm SVG bytes, then independently inspect
ink positions, layer order, or the expected absence of ink. Successful
parity alone cannot catch a layer omitted by both targets. Keep links and
selection overlays out of the SVG; test interaction against the layout
snapshot.
