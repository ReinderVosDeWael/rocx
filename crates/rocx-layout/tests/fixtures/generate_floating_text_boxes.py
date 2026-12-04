"""Build page-relative locked-canvas text boxes and no-drawing controls."""

import argparse
from copy import deepcopy
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.shared import Twips

from generate_keep_next import W, base_document, deterministic_docx
from generate_labeled_shapes import a, wp

HERE = Path(__file__).resolve().parent
MODES = ("normal", "short", "normal-control", "short-control", "beyond-page", "square", "behind")
WIDTH = 84 * 12700
HEIGHT = 44 * 12700


def generate(mode):
    doc = base_document("Page-relative floating text box controls (#55 and #56)")
    doc.sections[0].page_width = Twips(4200)
    doc.sections[0].page_height = Twips(2080 if mode.startswith("short") else 2800)
    for text in ("One", "Two", "Three", "Four", "Five", "Six"):
        doc.add_paragraph(text)
    paragraph = doc.add_paragraph()
    if not mode.endswith("-control"):
        seed = Document(HERE / "physical-labeled-shape-floating.docx")
        drawing = deepcopy(seed.paragraphs[1].runs[0]._r.find(f"{W}drawing"))
        anchor = drawing[0]
        for node in (anchor.find(wp("extent")), *drawing.iter(a("ext")), *drawing.iter(a("chExt"))):
            node.set("cx", str(WIDTH))
        if mode == "beyond-page":
            anchor.find(wp("positionH")).find(wp("posOffset")).text = str(130 * 12700)
        if mode == "square":
            wrap = anchor.find(wp("wrapNone"))
            wrap.tag = wp("wrapSquare")
            wrap.set("wrapText", "bothSides")
        if mode == "behind":
            anchor.set("behindDoc", "1")
        paragraph.add_run()._r.append(drawing)
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, mode):
    readable = Document(BytesIO(data))
    assert [p.text for p in readable.paragraphs] == [
        "One", "Two", "Three", "Four", "Five", "Six", "", "After",
    ]
    assert not readable.inline_shapes
    with ZipFile(BytesIO(data)) as package:
        root = ET.fromstring(package.read("word/document.xml"))
        anchors = root.findall(f".//{wp('anchor')}")
        if mode.endswith("-control"):
            assert not anchors
            return
        anchor, = anchors
        assert anchor.get("behindDoc") == ("1" if mode == "behind" else "0")
        assert anchor.find(wp("wrapSquare" if mode == "square" else "wrapNone")) is not None
        assert anchor.find(wp("extent")).attrib == {"cx": str(WIDTH), "cy": str(HEIGHT)}
        for axis, offset in (("H", 130 if mode == "beyond-page" else 112), ("V", 28)):
            pos = anchor.find(wp(f"position{axis}"))
            assert pos.get("relativeFrom") == "page"
            assert pos.findtext(wp("posOffset")) == str(offset * 12700)
        assert tuple(line.text for line in anchor.iter(a("t"))) == ("First line", "Second line")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        fixture = HERE / f"physical-floating-textbox-{mode}.docx"
        if args.generate:
            fixture.write_bytes(data)
        elif fixture.read_bytes() != data:
            parser.exit(1, f"{fixture.name} differs from independent regeneration\n")
    print("Floating text boxes and empty anchor controls reproduce.")
