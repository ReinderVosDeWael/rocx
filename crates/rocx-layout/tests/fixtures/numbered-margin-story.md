# Read-only numbered margin stories (#49 / #48)

A two-section fixture uses the same authored concrete numbering ID in
the body, default header, and default footer. The header repeats `4.`
and `5.` and the footer repeats `4.` on their selected sheets, while
the body sequence remains `4.` and `5.`. The second section inherits
both margin parts. The generated label has its own glyph clusters
and leaves the paragraph text and source hit ranges unchanged.

A body insertion retains the story and numbering parts byte-for-byte.
This does not qualify numbering in notes, comments or floating
stories, or mixed numbering with links and stored fields.

```sh
python3 -B crates/rocx-layout/tests/fixtures/generate_numbered_margin_story.py
python3 -B tools/validate_ooxml.py crates/rocx-layout/tests/fixtures/physical-numbered-margin-story.docx
cargo test --locked -p rocx-layout --test numbered_margin_story
```
