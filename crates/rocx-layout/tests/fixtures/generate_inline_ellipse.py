"""Generate and verify the independent standalone DrawingML ellipse fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Twips
from lxml import etree

from generate_keep_next import W, base_document, deterministic_docx

FIXTURE = Path(__file__).with_name("physical-inline-ellipse.docx")
MAIN = "word/document.xml"
CANVAS = "http://schemas.openxmlformats.org/drawingml/2006/lockedCanvas"
DRAWING = f"""<w:drawing xmlns:w="{W[1:-1]}"
    xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
    xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:lock="{CANVAS}">
  <wp:inline>
    <wp:extent cx="508000" cy="304800"/>
    <wp:docPr id="3" name="Ellipse"/>
    <a:graphic><a:graphicData uri="{CANVAS}">
      <lock:lockedCanvas>
        <a:nvGrpSpPr><a:cNvPr id="1" name="Canvas"/><a:cNvGrpSpPr/></a:nvGrpSpPr>
        <a:grpSpPr><a:xfrm>
          <a:off x="0" y="0"/><a:ext cx="508000" cy="304800"/>
          <a:chOff x="0" y="0"/><a:chExt cx="508000" cy="304800"/>
        </a:xfrm></a:grpSpPr>
        <a:sp>
          <a:nvSpPr><a:cNvPr id="2" name="Ellipse"/><a:cNvSpPr/></a:nvSpPr>
          <a:spPr>
            <a:xfrm><a:off x="0" y="0"/><a:ext cx="508000" cy="304800"/></a:xfrm>
            <a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>
            <a:solidFill><a:srgbClr val="209050"/></a:solidFill>
          </a:spPr>
        </a:sp>
      </lock:lockedCanvas>
    </a:graphicData></a:graphic>
  </wp:inline>
</w:drawing>"""


CASES = {
    "": (304800, "209050", 1250),
    "-fit": (305197, "209050", 1160),
    "-spill": (305395, "209050", 1160),
    "-recolor": (305197, "B04070", 1160),
}


def generate(height, fill, page_height):
    doc = base_document("Physical standalone inline ellipse fixture (#56)")
    doc.sections[0].page_height = Twips(page_height)
    doc.add_paragraph("Before")
    run = doc.add_paragraph().add_run()
    drawing = DRAWING.replace('cy="304800"', f'cy="{height}"').replace('val="209050"', f'val="{fill}"')
    run._r.append(etree.fromstring(drawing, etree.XMLParser(remove_blank_text=True)))
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, height, fill, page_height):
    doc = Document(BytesIO(data))
    assert [paragraph.text for paragraph in doc.paragraphs] == ["Before", "", "After"]
    shape, = doc.inline_shapes
    assert (int(shape.width), int(shape.height)) == (508000, height)
    assert doc.sections[0].page_height.twips == page_height

    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
        rels = ET.fromstring(package.read("word/_rels/document.xml.rels"))
        assert not any(path.startswith("word/media/") for path in package.namelist())
    assert all(rel.get("Type").split("/")[-1] not in {"image", "chart"} for rel in rels)
    assert [child.tag for child in body] == [f"{W}p"] * 3 + [f"{W}sectPr"]
    run, = body[1]
    drawing, = run
    inline, = drawing
    extent, _, graphic = inline
    assert extent.attrib == {"cx": "508000", "cy": str(height)}
    graphic_data, = graphic
    assert graphic_data.attrib == {"uri": CANVAS}
    canvas, = graphic_data
    assert canvas.tag == f"{{{CANVAS}}}lockedCanvas"
    _, group, ellipse = canvas
    _, properties = ellipse
    assert [node.tag for node in properties] == [qn(f"a:{tag}") for tag in ("xfrm", "prstGeom", "solidFill")]
    assert properties[1].attrib == {"prst": "ellipse"}
    assert properties[2].find(qn("a:srgbClr")).attrib == {"val": fill}
    for transform in (group[0], properties[0]):
        assert not transform.attrib
        assert all(node.attrib == (extent.attrib if "cx" in node.attrib else {"x": "0", "y": "0"})
                   for node in transform)


def compare(original, changed, old, new, occurrences):
    with ZipFile(BytesIO(original)) as a, ZipFile(BytesIO(changed)) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [MAIN]
        assert a.read(MAIN).count(old) == occurrences
        assert a.read(MAIN).replace(old, new) == b.read(MAIN)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    fixtures = {suffix: generate(*case) for suffix, case in CASES.items()}
    compare(fixtures["-fit"], fixtures["-spill"], b'cy="305197"', b'cy="305395"', 4)
    compare(fixtures["-fit"], fixtures["-recolor"], b'val="209050"', b'val="B04070"', 1)
    for suffix, data in fixtures.items():
        verify(data, *CASES[suffix])
        path = FIXTURE.with_stem(FIXTURE.stem + suffix)
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name}: bytes differ from independent regeneration\n")
    print("Standalone ellipse fixtures reproduce the extent and recolor controls.")
