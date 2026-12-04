"""Generate square right-angle controls and non-square transform witnesses."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.shared import Pt

from generate_inline_bmp import bitmap
from generate_keep_next import base_document, deterministic_docx

CASES = {
    "zero": (40, "0"),
    "quarter": (40, "5400000"),
    "half": (40, "10800000"),
    "three-quarter": (40, "16200000"),
    "diagonal": (40, "2700000"),
    "non-square": (34, "5400000"),
}


def generate(case):
    height, rotation = CASES[case]
    doc = base_document("Physical inline bitmap rotation fixture (#55)")
    doc.add_paragraph("Before")
    shape = doc.add_paragraph().add_run().add_picture(
        BytesIO(bitmap()), width=Pt(40), height=Pt(height),
    )
    transform, = shape._inline.xpath(".//pic:spPr/a:xfrm")
    transform.set("rot", rotation)
    doc.add_paragraph("After")
    source = deterministic_docx(doc)
    checked = Document(BytesIO(source))
    inline, = checked.inline_shapes
    assert (inline.width.pt, inline.height.pt) == (40, height)
    xfrm, = inline._inline.xpath(".//pic:spPr/a:xfrm")
    assert dict(xfrm.attrib) == {"rot": rotation}
    with ZipFile(BytesIO(source)) as package:
        media, = [part for part in package.namelist() if part.startswith("word/media/")]
        assert package.read(media) == bitmap()
    return source


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for case in CASES:
        data = generate(case)
        path = Path(__file__).with_name(f"physical-inline-rotation-{case}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Inline rotation fixtures reproduce with identical embedded BMP bytes.")
