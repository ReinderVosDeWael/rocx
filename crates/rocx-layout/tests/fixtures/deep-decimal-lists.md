# Direct nine-level decimal lists (#49)

The independent `physical-deep-decimal{,-alt}.docx` files define one direct
decimal abstract with levels 0–8 and two instances. The 24 numbered
paragraphs exercise descent through all nine levels, interleaving another
instance, moving up one level, and restarting the branch at its root. The
fixtures contain no explicit `lvlRestart`, numbering style links, instance
overrides, or replacement levels.

The alternate changes only the deepest level's start in `word/numbering.xml`,
from 3 to 7. The four deepest labels change; body geometry, caret positions
and all other labels stay the same. The test checks the exact labels across
page breaks, verifies that generated label ink is not a body hit, and
reopens a source-bound edit.

Use `open_sized_section_pages` in Rust/Python or `openSizedSectionPages` in
JavaScript. Compare Rust, installed CPython and Wasm outputs, including
exact DOCX preview bytes. This is coverage of the rocx profile, not Word
or Writer fidelity for two instances sharing an abstract.

```sh
uv run --offline --no-project --with python-docx==1.2.0 python -B \
  crates/rocx-layout/tests/fixtures/generate_deep_decimal_lists.py
```

Use `--generate` to regenerate. The script reads the packages back and
checks that the alternate differs in exactly one numbering property.
