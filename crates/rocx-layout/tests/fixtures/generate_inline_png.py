"""Generate and verify the independent inline PNG fixtures."""

import argparse
import struct
import zlib
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml.ns import qn
from docx.shared import Pt

from generate_keep_next import W, base_document, deterministic_docx

FIXTURES = ("physical-inline-png.docx", "physical-inline-png-alternate.docx")
PIXELS = (
    ((255, 0, 0, 255), (0, 255, 0, 128)),
    ((0, 0, 255, 255), (255, 255, 0, 0)),
)
EXTENT = {"cx": "508000", "cy": "431800"}  # 40 × 34 pt in EMU
MAIN = "word/document.xml"
MAIN_RELS = "word/_rels/document.xml.rels"
IMAGE_TARGET = "media/image1.png"
IMAGE = f"word/{IMAGE_TARGET}"
REL = "{http://schemas.openxmlformats.org/package/2006/relationships}"
CT = "{http://schemas.openxmlformats.org/package/2006/content-types}"


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(rows):
    # PNG scanlines have one filter byte before their RGBA samples.
    scanlines = b"".join(b"\0" + b"".join(bytes(pixel) for pixel in row) for row in rows)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(scanlines, level=9))
        + chunk(b"IEND", b"")
    )


def generate(image):
    doc = base_document("Physical inline PNG fixture (#133)")
    doc.add_paragraph("Before")
    doc.add_paragraph().add_run().add_picture(BytesIO(image), width=Pt(40), height=Pt(34))
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, image):
    doc = Document(BytesIO(data))
    section, = doc.sections
    assert (section.page_width.twips, section.page_height.twips) == (1600, 1250)
    margins = (section.left_margin, section.right_margin, section.top_margin, section.bottom_margin)
    assert all(margin.twips == 200 for margin in margins)
    assert section.gutter.twips == 0
    assert doc.styles["Normal"].font.size.pt == 12
    assert [p.text for p in doc.paragraphs] == ["Before", "", "After"]
    shape, = doc.inline_shapes
    assert (shape.width.pt, shape.height.pt) == (40, 34)

    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read(MAIN)).find(f"{W}body")
        relationships = ET.fromstring(package.read(MAIN_RELS))
        types = ET.fromstring(package.read("[Content_Types].xml"))
        styles = ET.fromstring(package.read("word/styles.xml"))
        assert [name for name in package.namelist() if name.startswith("word/media/")] == [IMAGE]
        assert package.read(IMAGE) == image

    assert styles.find(f"{W}docDefaults") is None
    assert [child.tag for child in body] == [f"{W}p"] * 3 + [f"{W}sectPr"]
    for paragraph, text in ((body[0], "Before"), (body[2], "After")):
        run, = paragraph
        node, = run
        assert run.tag == f"{W}r" and not run.attrib
        assert node.tag == f"{W}t" and not node.attrib and node.text == text
    assert body[-1].find(f"{W}headerReference") is None
    assert body[-1].find(f"{W}footerReference") is None

    run, = body[1]
    drawing, = run
    inline, = drawing
    assert run.tag == f"{W}r" and not run.attrib
    assert drawing.tag == f"{W}drawing" and not drawing.attrib
    assert inline.tag == qn("wp:inline")
    assert not inline.attrib
    assert inline.find(qn("wp:extent")).attrib == EXTENT
    graphic_data = inline.find(f"{qn('a:graphic')}/{qn('a:graphicData')}")
    picture, = graphic_data
    assert picture.tag == qn("pic:pic")
    fill = picture.find(qn("pic:blipFill"))
    assert [child.tag for child in fill] == [qn("a:blip"), qn("a:stretch")]
    embed = fill[0].get(qn("r:embed"))
    assert embed and fill[0].attrib == {qn("r:embed"): embed}
    transform = picture.find(f"{qn('pic:spPr')}/{qn('a:xfrm')}")
    assert not transform.attrib
    assert transform.find(qn("a:off")).attrib == {"x": "0", "y": "0"}
    assert transform.find(qn("a:ext")).attrib == EXTENT

    selected, = relationships.findall(f"{REL}Relationship[@Type='{RT.IMAGE}']")
    assert selected.attrib == {"Id": embed, "Type": RT.IMAGE, "Target": IMAGE_TARGET}
    for story in (RT.HEADER, RT.FOOTER):
        assert relationships.findall(f"{REL}Relationship[@Type='{story}']") == []
    png_type, = types.findall(f"{CT}Default[@Extension='png']")
    assert png_type.get("ContentType") == "image/png"
    assert types.find(f"{CT}Override[@PartName='/{IMAGE}']") is None


def verify_image_only(original, alternate):
    with ZipFile(BytesIO(original)) as left, ZipFile(BytesIO(alternate)) as right:
        assert left.namelist() == right.namelist()
        assert [name for name in left.namelist() if left.read(name) != right.read(name)] == [IMAGE]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    images = (png(PIXELS), png(PIXELS[::-1]))
    generated = tuple(generate(image) for image in images)
    for data, image in zip(generated, images):
        verify(data, image)
    verify_image_only(*generated)
    for name, data in zip(FIXTURES, generated):
        fixture = Path(__file__).with_name(name)
        if args.generate:
            fixture.write_bytes(data)
        elif data != fixture.read_bytes():
            parser.exit(1, f"{name}: bytes differ from independent regeneration\n")
    print("Fixtures OK: reproducible ZIPs, direct inline PNG, media-only payload change")
