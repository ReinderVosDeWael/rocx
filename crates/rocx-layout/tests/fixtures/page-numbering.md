# Logical page numbering

These python-docx packages contain ordinary text on five physical
sheets: two decimal, two lower Roman, then one decimal. There are no
page fields. Numbering metadata is separate from the physical sheet
index and the scalar source hit.

| Fixture | Logical labels |
| --- | --- |
| `physical-page-numbering-restart.docx` | `1`, `2`, `vii`, `viii`, `9` |
| `physical-page-numbering-continue.docx` | `1`, `2`, `iii`, `iv`, `5` |
| `physical-page-numbering-overflow.docx` | The second lower-Roman sheet would be 4000; refuse the unsupported range. |

`python -B generate_page_numbering.py` independently opens and verifies
these files. Pass `--generate` to recreate them.
