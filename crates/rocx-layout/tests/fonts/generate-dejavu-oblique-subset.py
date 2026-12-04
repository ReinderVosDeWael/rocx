"""Regenerate the pinned oblique face with the Book subset's options."""

from hashlib import sha256
from pathlib import Path
import runpy
import sys

if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(f"Usage: {sys.argv[0]} SOURCE.ttf OUTPUT.ttf")
    source = Path(sys.argv[1]).read_bytes()
    if sha256(source).hexdigest() != "2d7b524ce7d51db78591b4e19c8185b89f3af0aa6534c5e524cf0c6f4ea673de":
        raise SystemExit("Wrong DejaVu Sans Oblique source; see README.md")
    subset = runpy.run_path(str(Path(__file__).with_name("generate-noto-subset.py")))["subset"]
    ranges = ((0x20, 0x7E), (0xA0, 0xFF), (0x300, 0x36F), (0x2010, 0x2026), (0x1F600, 0x1F600))
    Path(sys.argv[2]).write_bytes(subset(source, ranges, retain_names=False))
