# Direct bookmark-link fixtures (#51)

The independently authored `physical-bookmark-link.docx` contains two
`w:anchor` hyperlinks after an emoji. The first spans physical sheets, and
both links resolve to the same nonempty range in the following body paragraph.
The `-plain` companion unwraps only the hyperlinks, retaining all runs and
bookmark markers. The `-unresolved` variant changes only the target spelling
to a nonmatching case; the `-cluster` variant cuts the `ffi` ligature in
`office` at the link end. The latter two are valid packages but do not meet
the guarded layout contract.

The `-point` companion moves only `w:bookmarkEnd`, immediately after
`w:bookmarkStart` and before the same `Target` run. Both links now resolve
to paragraph 1, scalar 2 with equal start and end. The caret remains
addressable on its original later sheet, and there is no selection
rectangle for the point. Warm opening reuses the body pages, and unrelated
previews preserve both markers and link targets. The `-point-cluster`
companion places the point between `of` and `fice`, which cuts a shaped
ligature and is rejected.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_bookmark_links.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-bookmark-link*.docx
```

Run the generator with `--generate` to regenerate fixtures or `--edited`
with a native `next_page_sections --bookmark-link-edit` output to verify the
preview. All non-main package payloads, both link subtrees, and the
destination markers must be byte-identical.
