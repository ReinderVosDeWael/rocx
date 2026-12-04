"""Generate axis-only standalone picture flips and a combined crop control."""

import argparse
from io import BytesIO
from pathlib import Path

from docx import Document
from docx.oxml import OxmlElement
from docx.shared import Pt

from generate_inline_bmp import bitmap
from generate_keep_next import base_document, deterministic_docx

CASES = {
    "horizontal": {"flipH": "1"},
    "vertical": {"flipV": "true"},
    "off": {"flipH": "0", "flipV": "false"},
    "with-crop": {"flipH": "1"},
}


def generate(case):
    doc = base_document("Physical inline bitmap flip fixture (#55)")
    doc.add_paragraph("Before")
    shape = doc.add_paragraph().add_run().add_picture(BytesIO(bitmap()), width=Pt(40), height=Pt(34))
    transform, = shape._inline.xpath(".//pic:spPr/a:xfrm")
    for name, value in CASES[case].items():
        transform.set(name, value)
    if case == "with-crop":
        fill, = shape._inline.xpath(".//pic:blipFill")
        crop = OxmlElement("a:srcRect")
        crop.set("l", "50000")
        fill.insert(1, crop)
    doc.add_paragraph("After")
    source = deterministic_docx(doc)
    check = Document(BytesIO(source))
    actual, = check.inline_shapes
    assert (actual.width.pt, actual.height.pt) == (40, 34)
    xfrm, = actual._inline.xpath(".//pic:spPr/a:xfrm")
    assert dict(xfrm.attrib) == CASES[case]
    return source


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for case in CASES:
        data = generate(case)
        path = Path(__file__).with_name(f"physical-inline-flip-{case}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Axis-only flip fixtures reproduce with identical embedded bitmap payloads.")
