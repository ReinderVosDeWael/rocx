# Exact fixed-grid row height (#50)

Regenerate with `python3 -B crates/rocx-layout/tests/fixtures/generate_exact_table_row_height.py --generate`.
Omit `--generate` to verify serialized bytes and independent `python-docx`
and package readback.

The second row of the fitting fixture declares `w:hRule="exact"` and
`w:val="700"` on `w:trHeight` (35 pt, 2240 layout units). It is unsplittable
and moves `After` to sheet four; cell text retains its original placement.
The clipping variant differs only in that height value. It requests 359
twips (1149 rounded layout units), one unit less than the cell's 894-unit
line box plus two 128-unit margins. The guarded opening must reject the
variant rather than clip or enlarge the row.

Native Rust, installed Python and JavaScript/Wasm consumers use this
pair to check geometry or rejection. A following-paragraph preview must
leave the table intact and produce the same DOCX bytes on each host.
