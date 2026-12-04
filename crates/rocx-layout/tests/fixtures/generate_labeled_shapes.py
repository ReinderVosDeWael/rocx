"""Create independent labeled shape and multiline text box controls."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.shared import Twips
from lxml import etree

from generate_inline_ellipse import CANVAS, DRAWING, MAIN
from generate_keep_next import W, base_document, deterministic_docx

WP = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
MODES = ("rectangle", "ellipse", "textbox", "floating", "oversize")
WIDTH, HEIGHT = 72 * 12700, 44 * 12700


def a(local):
    return f"{{{A}}}{local}"


def wp(local):
    return f"{{{WP}}}{local}"


def texts(mode):
    return {
        "rectangle": ("Rect",), "ellipse": ("Oval",),
        "oversize": ("Quarterly results for North and East",),
    }.get(mode, ("First line", "Second line"))


def label(parent, lines, multiline):
    box = etree.SubElement(parent, a("txSp"))
    body = etree.SubElement(box, a("txBody"))
    etree.SubElement(body, a("bodyPr"), anchor="ctr")
    for line in lines:
        p = etree.SubElement(body, a("p"))
        etree.SubElement(p, a("pPr"), algn="l" if multiline else "ctr")
        r = etree.SubElement(p, a("r"))
        props = etree.SubElement(r, a("rPr"), sz="1000", b="0", i="0")
        fill = etree.SubElement(props, a("solidFill"))
        etree.SubElement(fill, a("srgbClr"), val="2050B0")
        etree.SubElement(r, a("t")).text = line
        end = etree.SubElement(p, a("endParaRPr"), **dict(props.attrib))
        end.append(etree.fromstring(etree.tostring(fill)))
    return box


def generate(mode):
    doc = base_document("Labeled shape and text box controls (#56)")
    doc.sections[0].page_width = Twips(4200)
    doc.sections[0].page_height = Twips(2800)
    doc.add_paragraph("Before")
    run = doc.add_paragraph().add_run()
    drawing = etree.fromstring(
        DRAWING.replace('cx="508000"', f'cx="{WIDTH}"').replace('cy="304800"', f'cy="{HEIGHT}"'),
        etree.XMLParser(remove_blank_text=True),
    )
    canvas = drawing.find(f".//{{{CANVAS}}}lockedCanvas")
    shape = canvas.find(a("sp"))
    properties = shape.find(a("spPr"))
    if mode in ("rectangle", "ellipse", "oversize"):
        properties.find(a("prstGeom")).set("prst", "ellipse" if mode == "ellipse" else "rect")
        properties.find(f"{a('solidFill')}/{a('srgbClr')}").set("val", "F0EFE0")
        outline = etree.SubElement(properties, a("ln"), w="12700")
        etree.SubElement(etree.SubElement(outline, a("solidFill")), a("srgbClr"), val="202020")
        box = label(shape, texts(mode), False)
        etree.SubElement(box, a("useSpRect"))
    else:
        box = label(canvas, texts(mode), True)
        box.append(properties.find(a("xfrm")))
        canvas.remove(shape)
    if mode == "floating":
        inline = drawing[0]
        inline.tag = wp("anchor")
        inline.attrib.update(dict(simplePos="0", relativeHeight="1", behindDoc="0", locked="0", layoutInCell="0", allowOverlap="1"))
        inline.insert(0, etree.Element(wp("simplePos"), x="0", y="0"))
        for index, (axis, offset) in enumerate((("H", 112), ("V", 28)), 1):
            position = etree.Element(wp(f"position{axis}"), relativeFrom="page")
            etree.SubElement(position, wp("posOffset")).text = str(offset * 12700)
            inline.insert(index, position)
        inline.insert(4, etree.Element(wp("wrapNone")))
    run._r.append(drawing)
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "", "After"]
    assert len(doc.inline_shapes) == (0 if mode == "floating" else 1)
    with ZipFile(BytesIO(data)) as package:
        drawing = ET.fromstring(package.read(MAIN)).find(f".//{W}drawing")
        placement, = drawing
        assert placement.tag == wp("anchor" if mode == "floating" else "inline")
        assert placement.find(wp("extent")).attrib == {"cx": str(WIDTH), "cy": str(HEIGHT)}
        assert tuple(t.text for t in drawing.iter(a("t"))) == texts(mode)
        if mode == "floating":
            assert placement.find(wp("wrapNone")) is not None
            assert all(placement.find(wp(f"position{axis}")).get("relativeFrom") == "page" for axis in ("H", "V"))
        for props in drawing.iter(a("rPr")):
            assert props.get("sz") == "1000"
            assert props.find(f"{a('solidFill')}/{a('srgbClr')}").get("val") == "2050B0"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-labeled-shape-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Labeled shapes and text boxes reproduce with independent XML readback.")
