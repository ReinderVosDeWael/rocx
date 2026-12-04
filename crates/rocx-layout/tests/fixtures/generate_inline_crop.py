"""Generate a standalone picture showing only its lower-right quadrant (#55)."""

import argparse
from io import BytesIO
from pathlib import Path

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt

from generate_inline_bmp import bitmap, rewrite
from generate_keep_next import base_document, deterministic_docx

MAIN = "word/document.xml"


def generate():
    doc = base_document("Physical inline cropped bitmap fixture (#55)")
    doc.add_paragraph("Before")
    shape = doc.add_paragraph().add_run().add_picture(BytesIO(bitmap()), width=Pt(40), height=Pt(34))
    fill, = shape._inline.xpath(".//pic:blipFill")
    crop = OxmlElement("a:srcRect")
    crop.set("l", "50000")
    crop.set("t", "50000")
    fill.insert(1, crop)
    doc.add_paragraph("After")
    source = deterministic_docx(doc)
    check = Document(BytesIO(source))
    actual, = check.inline_shapes
    assert (actual.width.pt, actual.height.pt) == (40, 34)
    rectangle, = actual._inline.xpath(".//a:srcRect")
    assert rectangle.tag == qn("a:srcRect") and dict(rectangle.attrib) == {"l": "50000", "t": "50000"}
    return {
        "": source,
        "-empty": rewrite(source, MAIN, lambda data: data.replace(
            b'<a:srcRect l="50000" t="50000"/>', b'<a:srcRect l="50000" t="50000" r="50000"/>'
        )),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for suffix, data in generate().items():
        path = Path(__file__).with_name(f"physical-inline-crop{suffix}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Inline crop retains its media and extent; the empty crop changes only document.xml.")
