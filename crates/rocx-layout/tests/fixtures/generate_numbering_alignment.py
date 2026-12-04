"""Isolate physical alignment on a default-tab decimal list."""

import argparse
from io import BytesIO
from pathlib import Path

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Pt

from generate_decimal_lists import add
from generate_keep_next import deterministic_docx
from generate_list_suffixes import generate as generate_suffix

HERE = Path(__file__).resolve().parent
CASES = {"left": ("left", 36), "center": ("center", 36),
         "right": ("right", 36), "outside": ("right", 10)}


def generate(alignment, margin):
    doc = Document(BytesIO(generate_suffix("tab")))
    level, = doc.part.numbering_part.element.xpath("w:abstractNum/w:lvl")
    add(level, "lvlJc", val=alignment)
    doc.sections[0].left_margin = Pt(margin)
    data = deterministic_docx(doc)
    reopened = Document(BytesIO(data))
    assert reopened.sections[0].left_margin.pt == margin
    assert reopened.part.numbering_part.element.xpath(
        "w:abstractNum/w:lvl/w:lvlJc/@w:val") == [alignment]
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for name, (alignment, margin) in CASES.items():
        path = HERE / f"physical-numbering-alignment-{name}.docx"
        data = generate(alignment, margin)
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("Physical numbering alignment controls reproduce.")
