# Overlapping paragraph-local bookmarks (#51)

Two links in the source paragraph target `First` and `Second` in the
text `ABCDE`. Swapping only the two end IDs changes crossing ranges
`[1, 3)` and `[2, 4)` into nested ranges `[1, 4)` and `[2, 3)`.
The API reports both in start-marker order, not end-marker order.
The plain control has the same text without links or markers.

Rust `bookmarks()` / `bookmark_links()`, Python `bookmarks_json()` /
`bookmark_links_json()`, and JavaScript `bookmarks()` / `bookmarkLinks()`
report the destinations. Neither range adds a paint layer or changes
body hits. Both paragraphs reject preview edits; editing the third
paragraph changes `After` to `Af!ter` and retains markers and links.
Cross-paragraph, ambiguous, and cluster-cutting ranges remain guarded.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_overlap_bookmarks.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-bookmarks-{overlap,nested,plain}.docx
```
