# Mixed and legal multilevel labels (#49)

These controls use the nine-level linked list with a level-1 lower
Roman counter starting at 4 and a current-level `%2.` template.
Level 2 uses the cumulative `%1.%2.%3.` template. Its label is
`2.iv.1.` without legal numbering and `2.4.1.` with explicit
`w:isLgl`. `w:isLgl w:val="0"` matches omission in the rocx profile.
The deepest level's label retains the Roman ancestor regardless of
the earlier legal-numbering switch. A reference to a
future level is guarded.

Writer 25.8.7.3 printed `iv.` for `Branch 2` and `2.iv.1.` for
`Branch 3` in the omission control. It printed `2.4.1.` for
`Branch 3` in both the true and explicit-false controls. The
observed difference does not qualify Word behavior.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_mixed_list_labels.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-mixed-list-labels-*.docx
cargo test --locked -p rocx-layout --test mixed_list_labels
```
