# Physical inline GIF fixture (#55)

`generate_inline_gif.py` creates the fixture independently with `python-docx`
and Pillow. The 16 × 16 GIF has two solid regions and is placed at a
40 × 34 pt declared extent. The small sheet forces the atomic picture onto
the second page between two ordinary body paragraphs. The companion
packages contain an animated replacement, truncated raster data, or a
deliberately wrong MIME declaration.

Run the generator without `--generate` to verify deterministic package
reproduction, the declared extent, the relationship target, and the decoded
source pixels. Rust and the installed Python and Wasm consumers check that
paint uses the original bytes and that the picture adds no editable rows
or caret targets. The neighboring edit preserves package media and drawing
markup.
