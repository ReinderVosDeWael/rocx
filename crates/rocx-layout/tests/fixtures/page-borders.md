# Physical page borders (Forgejo #47)

Generate with `python generate_page_borders.py --generate`, using
`python-docx`. Without `--generate`, the script verifies independent
readback and reproducibility of all four packages.

- `physical-page-borders.docx` has the catalog's page-relative first-page
  border (navy single horizontal edges and gray dashed vertical edges, behind
  the content). Its second section uses default text-relative front paint for
  two edges on non-first pages. The physical sequence includes an odd-section
  parity sheet; only sheets 1 and 6 display borders.
- `physical-page-borders-plain.docx` has the same body and section metrics
  without borders. The warm opening must reuse body geometry.
- `physical-page-borders-art.docx` changes the first top edge to an unsupported
  art style and must be rejected instead of rendering an incomplete border.
- `physical-page-borders-header.docx` adds a plain header that the second
  section inherits. Its page-relative first section is still within scope,
  but the later text-relative border and inherited header combination rejects.

The preview test inserts into ordinary body text in the later section,
compares complete native/Python/Wasm output bytes, and checks independently
that both border groups and all unrelated ZIP payloads are preserved.
