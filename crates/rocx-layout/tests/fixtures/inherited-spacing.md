# Sectioned inherited body spacing (#44)

The independent `physical-inherited-spacing-{control,inherited}.docx` pair
differs only in `word/styles.xml`. The `docDefaults` paragraph spacing
sets `after=200` twips and `line=276`, `lineRule=auto`. The default `Normal`
adds `before=100`. An explicitly selected three-level style chain instead
sets `after=220`, `before=250`, and then `line=300`; an unrelated explicit
style uses the document defaults without inheriting `Normal`. A direct
override resets both gaps to zero and the line multiplier to 1×. The control
uses zero gaps and 1× at every layer.

The native test checks the expected gaps and line advances, unchanged wraps
and scalar hits (including an astral character and a hard break), warm/cold
physical rows after an edit, and exact equality with the ordinary native
editor's neighboring insertion. The fixture is not a viewer fidelity oracle.

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_inherited_spacing.py`
with `python-docx` installed to verify reproducibility and readback.
Use `--preview PATH` to independently check the exported insertion and all
non-main package payloads. To produce it, run the layout crate's
`next_page_sections` example on the inherited fixture with
`--inherited-spacing-edit`, writing stdout to a DOCX.
