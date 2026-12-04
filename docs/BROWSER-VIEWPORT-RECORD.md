# Long-document Firefox viewport witness (#66)

The checkout-only [launch command](../javascript/experimental-layout/demo/README.md#long-document-viewport-witness-66)
builds the production demo against a clean run-owned Cargo target. It only
changes staging: `python-docx` extends the tiny working-text sample to 101
paragraphs (one long editable paragraph, the four existing controls, and 96
numbered plain paragraphs), and the witness page loads an observer before the
unmodified demo. There is no new sample or test hook in the normal UI.

The observer records `render-page`/`page-svg` boundary events, actual Firefox
image decodes, and image insertions. It measures raw UTF-8 SVG reply bytes and
the corresponding raw-byte sum for mounted images at mutation-observer
checkpoints. These are counts and payload sizes, not the scheduler's private
maps or actual image memory. To force reproducible races, it holds real worker
messages (edit and reopen) or withholds promise completion after real Firefox
decode (cancel). The old opening/revision's four slots stay occupied until
the new layout commits. Releasing the gates must never mount the tagged ink;
releasing an old reply must not start a decode. The probe introduces no
artificial delays into the scroll/zoom timing cases.

## Recorded run

Production baseline: exact #138 `1c3573e9e7573f3addd958597cb9154d8f148337`.
Linux x86-64, Ryzen AI Max+ 395, Firefox 161.0 headless, GeckoDriver
0.37.1, Node 26.3.1, Rust 1.97.1, `wasm-bindgen` 0.2.130, `python-docx`
1.2.0. The long fixture paginated to 235 sheets in a 900 × 914 CSS-pixel
viewport at device scale 1. CSS zoom changed sheet width from 320 to 640
CSS pixels without replacing the already decoded middle-page image. The
separate full-browser run for #138 was not repeated for this witness.

In each of three fresh browser sessions, the cross-page clipboard contained exactly
14 source scalars (`[4,18)` of paragraph 0), without a soft-wrap or page
separator. All 101 source paragraphs remained in order with the first ink
evicted, and the original native input kept focus and alignment with the
same caret when the first page was repainted. Each edit, cancel and reopen committed
with four old paints held. Of the twelve obsolete paints per run, none
mounted and none of the eight held replies entered decode. The middle
page's revisited SVG matched its first SHA-256 after eviction and a fresh
request.

| Action → decoded visible DOM in animation callback | Run 1 | Run 2 | Run 3 |
| --- | ---: | ---: | ---: |
| Open long DOCX → first visible page (sheet 1) | 45 ms | 49 ms | 45 ms |
| Jump to never-requested sheet 118 | 24 ms | 22 ms | 19 ms |
| Zoom to 200% on retained sheet 118 | 5 ms | 2 ms | 2 ms |
| Return to 100% on retained sheet 118 | 14 ms | 5 ms | 13 ms |
| Jump to never-requested sheet 232 | 76 ms | 12 ms | 17 ms |
| Revisit evicted sheet 118 in the same session | 9 ms | 17 ms | 5 ms |
| Return to evicted first sheet and its caret | 4 ms | 5 ms | 4 ms |

Every run saw 63 long-document page requests/replies and 51 mounts. The
peak was **7 mounted** and **4 observed in flight** (waiting for a delivered
reply or for decode completion); the separate reply and decode peaks were
also 4. Raw SVGs ranged from 1,937 to 5,455 UTF-8 bytes; the first was
5,113 B, sheet 118 was 4,757 B, and the peak mounted payload sum was
32,379 B. The fixed startup sample is excluded from all these counts.

| Sampled peak summed Firefox RSS (KiB) | Run 1 | Run 2 | Run 3 |
| --- | ---: | ---: | ---: |
| Blank session | 1,009,104 | 1,171,064 | 1,102,088 |
| Demo startup and long open | 1,153,516 | 1,251,796 | 1,246,396 |
| Scroll, zoom and copy | 1,248,356 | 1,290,308 | 1,338,112 |
| Gated transitions | 1,262,592 | 1,419,404 | 1,356,860 |

There were 111, 18 and 20 samples with no sampler errors. Process counts
and startup time varied. These are sampled peaks on a non-isolated host,
not an upper bound, and the differences are not attributable to the document.

The isolated M1 **browser proxy** was repeated separately on the unmodified
tiny working-text fixture. One trusted `X` keydown and one trusted
`beforeinput` matched revision 4's decoded ink and caret in one animation
callback, 4 ms after keydown on the browser clock. The accountant recorded
one proxy frame and zero presentation samples; it does not qualify #64.

## Replacement and settled process memory

On the #173 code stack (`e0b80c2`), the follow-up witness opened the same
two-sheet styled DOCX before and after the 235-sheet workload in two fresh
Firefox 161 headless sessions. Both runs preserved the short document's
source text on reopening. In each run, none of the 343 prior opening nodes
(235 overlays, seven mounted ink images, and 101 source paragraphs)
remained attached. This tests removal from the DOM, not garbage collection.

| Settled process-tree PSS (KiB) | Run 1 | Run 2 |
| --- | ---: | ---: |
| Short document before long open | 775,019 | 792,519 |
| Long document just opened | 781,035 | 795,622 |
| After scrolling, zooming and in-flight transitions | 893,374 | 905,762 |
| Same short document reopened | 897,639 | 906,042 |

The proportional set size sums Linux `smaps_rollup` PSS across the Firefox
process tree at each checkpoint. No process was unreadable in these runs.
The first run had ten processes throughout; the second had nine through
opening and ten after the transitions. The sampled summed RSS peaks were
1,493,672 and 1,513,224 KiB.

PSS did **not** return to the opening short-document reading after replacing
the long document. The witness cannot attribute retained memory to browser
process startup, Wasm allocation, image caches or graphics surfaces. Keep
the isolated reclamation gate open; the result does not justify a change in
the scheduler or a memory budget.

## Forced collection of detached objects

In two fresh headless Firefox 161 sessions on `609ee202`, the opt-in
`--collect-detached` probe still saw all 343 old objects alive by weak
reference immediately after replacement. One Firefox memory-minimization
round in each run cleared all 235 overlay, seven ink image, and 101
source paragraph weak references. A weak reference to the new mounted
ink still resolved to that same node. Forced collection ran after the
timed workload and the ordinary settled checkpoint.

| Browser process-tree PSS (KiB) | Run 1 | Run 2 |
| --- | ---: | ---: |
| Short document before long open | 752,042 | 584,130 |
| Short document reopened, before forcing collection | 836,837 | 653,543 |
| Short document after forced collection | 607,069 | 555,843 |

The tree shrank from ten processes to seven in both runs. The PSS drop
cannot be attributed to the detached nodes or a particular cache. The
weak references establish collection of the tracked DOM objects under
forced minimization, not spontaneous collection on a deadline or
release of decoded surfaces, browser caches, or Wasm allocations.
Those resource-specific gates remain open.
On the later `6dcd6e66` stack, the default mode still reported 343
detached nodes without a collection result. The opt-in replay on that
stack again cleared all 343 references in one round, retained the new
ink control, and dropped from ten processes to seven.

## Native resource ownership controls

The TIFF snapshot retains the validated source and BMP derivative
while it is still in use. A replacement BMP opening reuses the same
page positions; dropping the former snapshot then releases both old
allocations, as checked by weak references to the actual asset buffers.
The replacement remains readable. The painter test independently
checks that rebinding a new face releases the previous face and does
not retain its glyph outline entries. Clearing the cache releases the
remaining cached face once its source session and snapshot are dropped.

```sh
cargo test --locked -p rocx-layout --lib old_opening_media
cargo test --locked -p rocx-render --lib outline_cache_drops
```

These tests observe ownership in the shared Rust kernel. They do not
measure allocator RSS, JavaScript wrappers, decoded pixels, or the
browser's graphics surfaces.

## Limits and decision

- Timing ends at the first animation callback with the target page intersecting
  the viewport and its decoded image mounted. The callback can precede paint:
  no physical timing, compositor presentation, or same-frame ink/caret pixels
  were sampled. Instrumentation and synthetic controller actions affect the
  numbers; they do not set performance limits.
- The trust path for copy is an actual WebDriver mouse drag and Ctrl+C,
  with Firefox clipboard readback. The expected result is cut from the
  authored paragraph by Unicode scalar offsets, not from the rendered SVG.
  This is HTML reading order and clipboard evidence for one guarded profile,
  not a screen-reader or rich document audit.
- Summed process-tree RSS is sampled via Linux `ps` at nominal 100 ms
  intervals. The Firefox parent and its descendants include unrelated browser
  state and may double-count shared mappings or miss transient peaks; it does
  not separate Wasm, JS, browser image caches or compositor surfaces, and
  does not account for VRAM or processes outside the observed tree. Neither
  fewer mounts nor sampled RSS proves reclamation or a memory bound. The
  layout and overlay stack is still eager.
- This one synthetic profile does not justify finer-than-page paint
  invalidation. Keep page-level scheduling for the guarded SVG path while
  collecting repeated latency and memory data on realistic, including
  media-heavy, long documents; measure the full layout and caches separately.
  Physical-display M1 qualification and broader #66 acceptance remain open.
