# Trailing inline page break (#169)

Independent `python-docx` fixtures: body source paragraphs 0 `Before` and 1
`After`. The first fixture ends paragraph 0 with a standalone run containing
only `<w:br w:type="page"/>`; the flat fixture omits that run. Every remaining
package payload is byte-identical after removing that exact run.

Both use a guarded 12pt Normal style with template document defaults removed,
and explicit page size 1600 × 1680 twips and 200-twip body margins. The
1280-twip body height fits both 12pt lines on one sheet without the break.

Regenerate with `python generate_trailing_page_break.py --generate`; run
without arguments to check independent readback, raw XML shape, ZIP CRC,
pair equality and reproducible bytes.

## Logical start control

`physical-trailing-page-break-start.docx` adds exactly `w:bidi w:val="0"`
and `w:jc w:val="start"` to both paragraphs of the break fixture. The
generator independently reads back both texts and compares every ZIP
payload after removing only those paragraph properties. Geometry should
match the break fixture; previewing a successor edit must preserve both
paragraphs' direction and alignment declarations.
