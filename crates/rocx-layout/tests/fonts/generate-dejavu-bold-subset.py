"""Regenerate the bold DejaVu fixture with the regular subset's options."""

import hashlib
from pathlib import Path
import runpy
import sys


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(f"Usage: {sys.argv[0]} SOURCE.ttf OUTPUT.ttf")
    source = Path(sys.argv[1]).read_bytes()
    if hashlib.sha256(source).hexdigest() != (
        "5c1247acef7f2b8522a31742c76d6adcb5569bacc0be7ceaa4dc39dd252ce895"
    ):
        raise SystemExit("Wrong DejaVu Sans Bold source; see README.md")
    subset = runpy.run_path(str(Path(__file__).with_name("generate-noto-subset.py")))["subset"]
    ranges = ((0x20, 0x7E), (0xA0, 0xFF), (0x300, 0x36F), (0x2010, 0x2026), (0x1F600, 0x1F600))
    Path(sys.argv[2]).write_bytes(subset(source, ranges, retain_names=False))
