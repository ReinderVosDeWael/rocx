"""Generate and verify the independent standalone DrawingML ellipse fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from lxml import etree

from generate_keep_next import W, base_document, deterministic_docx

FIXTURE = Path(__file__).with_name("physical-inline-ellipse.docx")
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


def generate():
    doc = base_document("Physical standalone inline ellipse fixture (#56)")
    doc.add_paragraph("Before")
    run = doc.add_paragraph().add_run()
    run._r.append(etree.fromstring(DRAWING, etree.XMLParser(remove_blank_text=True)))
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data):
    doc = Document(BytesIO(data))
    assert [paragraph.text for paragraph in doc.paragraphs] == ["Before", "", "After"]
    shape, = doc.inline_shapes
    assert (shape.width.pt, shape.height.pt) == (40, 24)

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
    assert extent.attrib == {"cx": "508000", "cy": "304800"}
    graphic_data, = graphic
    assert graphic_data.attrib == {"uri": CANVAS}
    canvas, = graphic_data
    assert canvas.tag == f"{{{CANVAS}}}lockedCanvas"
    _, group, ellipse = canvas
    _, properties = ellipse
    assert [node.tag for node in properties] == [qn(f"a:{tag}") for tag in ("xfrm", "prstGeom", "solidFill")]
    assert properties[1].attrib == {"prst": "ellipse"}
    assert properties[2].find(qn("a:srgbClr")).attrib == {"val": "209050"}
    for transform in (group[0], properties[0]):
        assert not transform.attrib
        assert all(node.attrib == (extent.attrib if "cx" in node.attrib else {"x": "0", "y": "0"})
                   for node in transform)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    generated = generate()
    verify(generated)
    if args.generate:
        FIXTURE.write_bytes(generated)
    elif generated != FIXTURE.read_bytes():
        parser.exit(1, "Fixture bytes differ from independent regeneration\n")
    print("Fixture OK: standalone 40 × 24 pt ellipse, no relationships, reproducible ZIP")
