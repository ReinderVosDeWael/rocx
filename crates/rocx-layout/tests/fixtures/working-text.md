# Working text fixture (#98)

`working-text.docx` is generated independently with python-docx 1.2.0:

```sh
python crates/rocx-layout/tests/fixtures/generate_working_text.py --generate
python crates/rocx-layout/tests/fixtures/generate_working_text.py
```

One left-to-right, single-column section; no direct paragraph or run
formatting. Use the pinned `../fonts/DejaVuSans-subset.ttf` at 12 pt for
layout. The source paragraph sequence is:

| Body paragraph | Text (escapes show exact scalars) | Shape |
|---:|---|---|
| 0 | `Ae\u0301😀B` | Ordinary single `w:r/w:t`, edit target |
| 1 | `Keep` | Ordinary single `w:r/w:t`, unchanged sentinel |
| 2 | `""` | Runless, empty control case |
| 3 | `two runs` | Two runs (`two `, `runs`), control case |
| 4 | `one\ntwo` | One run with a hard break, control case |

Page width, height, left, right, top, and bottom are respectively
`1301, 1440, 201, 199, 200, 200` twips, or
`4163, 4608, 643, 637, 640, 640` in 1/64 pt units (rounded individually).
These are direct page metrics, not an oracle for shaped row geometry.

Apply these edits to paragraph 0 in order. Ranges are zero-based, half-open
Unicode scalar offsets in the text **after the preceding edit**, not UTF-8
bytes or UTF-16 units. Keep the combining mark decomposed.

| Step | Range | Replacement | Expected paragraph 0 after step |
|---:|---|---|---|
| 1 | `[4, 4)` | ` small words` (leading space) | `Ae\u0301😀 small wordsB` |
| 2 | `[1, 3)` | `o\u0301` | `Ao\u0301😀 small wordsB` |
| 3 | `[16, 17)` | empty string | `Ao\u0301😀 small words` |

After exporting step 3 to `exported.docx`, run:

```sh
python crates/rocx-layout/tests/fixtures/generate_working_text.py --export exported.docx
```

The checker reopens source and export using python-docx. It also checks the
other body paragraphs and section properties as XML and every non-main ZIP
entry as exact uncompressed payload bytes; it does not require identical
ZIP metadata or a particular run split in paragraph 0.
