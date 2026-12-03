"""Independent shaping oracle for the proposed mixed-face profile (no Cargo build)."""

import ctypes as c
import hashlib
from pathlib import Path
import runpy
import sys

from fontTools.ttLib import TTFont


bind = runpy.run_path(str(Path(__file__).with_name("generate-noto-subset.py")))["bind"]
hb = c.CDLL("libharfbuzz.so.0")
ptr, uint = c.c_void_p, c.c_uint


class Info(c.Structure):
    _fields_ = [(k, uint) for k in ("glyph", "mask", "cluster", "var1", "var2")]


class Position(c.Structure):
    _fields_ = [(k, c.c_int) for k in ("advance", "y_advance", "x", "y", "var")]


def shape(font, text):
    buf = bind(hb, "hb_buffer_create", ptr)()
    try:
        for scalar, ch in enumerate(text):
            bind(hb, "hb_buffer_add", None, ptr, uint, uint)(buf, ord(ch), scalar)
        bind(hb, "hb_buffer_set_content_type", None, ptr, c.c_int)(buf, 1)  # Unicode
        bind(hb, "hb_buffer_set_direction", None, ptr, c.c_int)(buf, 4)  # LTR
        latin = bind(hb, "hb_script_from_string", uint, c.c_char_p, c.c_int)(b"Latn", 4)
        bind(hb, "hb_buffer_set_script", None, ptr, uint)(buf, latin)
        bind(hb, "hb_shape", None, ptr, ptr, ptr, uint)(font, buf, None, 0)
        count = uint()
        info = bind(hb, "hb_buffer_get_glyph_infos", c.POINTER(Info), ptr, c.POINTER(uint))(
            buf, c.byref(count)
        )
        pos = bind(
            hb, "hb_buffer_get_glyph_positions", c.POINTER(Position), ptr, ptr
        )(buf, None)
        return [
            (g.glyph, g.cluster, p.advance, p.x, p.y)
            for g, p in zip(info[:count.value], pos[:count.value])
        ]
    finally:
        bind(hb, "hb_buffer_destroy", None, ptr)(buf)


def probe(path, expected):
    data = path.read_bytes()
    assert hashlib.sha256(data).hexdigest() == expected, path
    blob = bind(hb, "hb_blob_create_or_fail", ptr, c.c_char_p, uint, c.c_int, ptr, ptr)(
        data, len(data), 0, None, None
    )
    assert blob
    face = bind(hb, "hb_face_create", ptr, ptr, uint)(blob, 0)
    font = bind(hb, "hb_font_create", ptr, ptr)(face)
    try:
        with TTFont(path) as ttf:
            head, hhea, os2 = (ttf[tag] for tag in ("head", "hhea", "OS/2"))
            a_name = ttf.getBestCmap()[ord("A")]
            a = ttf["glyf"][a_name]
            print(path.name, ttf["name"].getDebugName(1), ttf["name"].getDebugName(2))
            print(
                "  upem, hhea(ascent, descent, gap), weight, fsSelection, macStyle:",
                head.unitsPerEm, (hhea.ascent, hhea.descent, hhea.lineGap),
                os2.usWeightClass, hex(os2.fsSelection), hex(head.macStyle),
            )
            print("  A bounds:", (a.xMin, a.yMin, a.xMax, a.yMax))
        # Include a cross-seam kerning control and a ligature inside the cache.
        samples = ("A", "AV", "Afi", "See Afi now", "See ", " now", "f", "i", "fi", "V")
        result = {text: shape(font, text) for text in samples}
        for text, glyphs in result.items():
            print(f"  {text!r}: {glyphs}")
        return result
    finally:
        for kind, handle in (("font", font), ("face", face), ("blob", blob)):
            bind(hb, f"hb_{kind}_destroy", None, ptr)(handle)


def main(directory, subsets):
    assert bind(hb, "hb_version_string", c.c_char_p)() == b"10.2.0"
    if subsets:
        regular = probe(directory / "DejaVuSans-subset.ttf",
                        "ac6e1cd9abc68c06cd7a56ea128d79b55fc0af4bc0be247b9f3737bf01ee11e4")
        bold = probe(directory / "DejaVuSans-Bold-subset.ttf",
                     "a8af352a6475348ef855f1b1bbb58c3aee4a12cf5137af6d238c5af4a1f1975a")
    else:
        regular = probe(directory / "DejaVuSans.ttf",
                        "ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280")
        bold = probe(directory / "DejaVuSans-Bold.ttf",
                     "5c1247acef7f2b8522a31742c76d6adcb5569bacc0be7ceaa4dc39dd252ce895")
    runs = regular["See "], bold["Afi"], regular[" now"]

    def measure(glyphs):
        du = sum(glyph[2] for glyph in glyphs)
        return du, (du * (12 * 64) + 1024) // 2048

    for kind, glyphs in (("regular", regular["See Afi now"]), ("mixed", sum(runs, []))):
        du, width = measure(glyphs)
        print(f"{kind} line: {du} design units, {width} layout units at 12 pt")
    rounded_runs = [measure(run)[1] for run in runs]
    print(f"incorrect separate rounding: {rounded_runs} -> {sum(rounded_runs)} layout units")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3) or (len(sys.argv) == 3 and sys.argv[2] != "--subsets"):
        raise SystemExit(f"Usage: {sys.argv[0]} DEJAVU_FONT_DIRECTORY [--subsets]")
    main(Path(sys.argv[1]), len(sys.argv) == 3)
