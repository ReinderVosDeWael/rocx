# Crossing body comment controls (#51)

In `ABCDE`, the first comment covers `BC` at `[1, 3)` and the second covers
`CD` at `[2, 4)`. Each direct range end is followed by a matching comment
reference. `After` is an unrelated edit target. The plain control retains
identical body text without the marks or comment part.

The simple and rich files differ only in `word/comments.xml`: the first
comment gains a second paragraph with bold text and an ordinary line break.
The metadata twin changes only the second comment's author and initials.
Neither variation changes the anchor markup or the body projection.
The range API exposes story runs separately from body layout. Tests cover
exact adjacent previews and rejection of a mismatched reference and a
range that cuts the `ffi` cluster. These fixtures do not establish how
Word displays comments or balloons.

The `physical-cross-comments-*` controls put overlapping anchors on
four different sheets. The marked and plain packages have the same
body geometry, selection and ink. An interior unmarked paragraph is
protected from edits, while previewing an edit after both ranges
preserves the comments part and endpoints. The `section` control
inserts a section break inside both ranges and remains unsupported.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_comment_ranges.py
python3 -B crates/rocx-layout/tests/fixtures/generate_cross_comments.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-comment-ranges-*.docx
```
