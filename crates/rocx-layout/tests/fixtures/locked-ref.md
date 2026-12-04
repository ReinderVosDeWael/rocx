# Clean locked body REF caches (#52)

The first paragraph defines `Destination` around `Live words`. The
following paragraph displays `See Cached words now`, with `Cached words`
as literal control text, a simple locked `REF Destination`, or a
complex locked `REF Destination`. A separate locked field names
`Missing` and retains the same saved result. No lookup, substitution,
automatic update, or navigation is performed.

The field paragraph is selectable and read-only. Editing `After`
preserves the instruction, bookmark, and saved cache. Unlocked, dirty,
or switched REF variants reject. This does not admit rich or nested
results, story REF, or arbitrary field instructions.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_locked_ref.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-locked-ref-*.docx
```
