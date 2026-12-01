# Line-numbering witnesses

These python-docx fixtures have two ordinary `NextPage` sections and four
physical sheets, with explicit 17 pt minimum line heights. Every authored
body line fits without wrapping. In the
numbered fixtures `countBy` is 2, `distance` is 240 twips, and A2/B2 are
suppressed. A5/B5 start new sheets. `start` is zero in section A and
either zero or 17 in section B. The control has neither line numbering
nor suppression.

Writer 25.8.7.3 drew these labels when exporting the generated packages.
The table omits rows with no label. This is not Word fidelity evidence.

| Restart | Start B | Section A | Section B |
| --- | ---: | --- | --- |
| `newPage` | 0 | A3=2, A6=2, A8=4 | B3=2, B6=2, B8=4 |
| `newPage` | 17 | A3=2, A6=2, A8=4 | B1=18, B4=20, B6=2, B8=4 |
| `newSection` | 0 | A3=2, A5=4, A7=6 | B3=2, B5=4, B7=6 |
| `newSection` | 17 | A3=2, A5=4, A7=6 | B1=18, B4=20, B6=22, B8=24 |
| `continuous` | 0 | A3=2, A5=4, A7=6 | B1=8, B4=10, B6=12, B8=14 |
| `continuous` | 17 | A3=2, A5=4, A7=6 | B1=18, B4=20, B6=22, B8=24 |

Use `python -B generate_line_numbering.py` to verify the archives and
regenerate them with `--generate`. For a visual cross-check, export
copies with `libreoffice --headless --convert-to pdf` and inspect their
margins with `pdftotext -layout`.
