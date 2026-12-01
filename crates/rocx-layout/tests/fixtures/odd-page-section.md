# Odd physical section start (#129)

Run `python3 -B crates/rocx-layout/tests/fixtures/generate_odd_page_section.py`
with python-docx 1.2.0 to verify the fixture; add `--generate` to regenerate.

As in the [variant stories fixture](variant-page-stories.md), the first
section owns seven paragraphs spread over three physical sheets.
The second section's terminal `sectPr` now specifies `oddPage`, so it
starts on sheet 5. Sheet 4 uses the preceding section's size but is
blank, including in the header/footer areas. The following section keeps
the inherited `First` header and the same body source indices.
