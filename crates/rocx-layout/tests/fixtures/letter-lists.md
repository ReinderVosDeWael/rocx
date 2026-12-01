# Direct alphabetic lists (Forgejo #49)

`physical-letter-lists.docx` and `physical-letter-lists-lower.docx` use
two interleaved concrete instances of one single-level abstract definition.
Each starts at 26 and has one explicit numbering tab and fixed hanging
indent. Only `w:numFmt` differs between the fixtures. Paragraph 3 wraps
and is the edit target at body scalar offset 5.

Writer's PDF export shows the repeated-letter rollover (`Z.`, `AA.`, `BB.`),
but continues numbering across both instances in this fixture. That export is
not the oracle for the layout engine's existing per-instance counter contract.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_letter_lists.py`
with `python-docx` 1.2.0 to verify both checked-in packages. Pass `--generate`
to regenerate them.
