"""Generate a linked standalone inline picture and its unlinked control."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt

from generate_direct_hyperlinks import MAIN, MAIN_RELS, REL
from generate_inline_bmp import bitmap
from generate_keep_next import W, base_document, deterministic_docx

TARGET = "https://example.invalid/picture"
NON_HTTP_TARGET = "mailto:reader@example.invalid"
MODES = ("plain", "linked", "mixed", "non-http")


def generate(mode):
    doc = base_document("Physical standalone picture hyperlink controls (#51)")
    doc.add_paragraph("Before")
    para = doc.add_paragraph()
    picture = para.add_run()
    picture.add_picture(BytesIO(bitmap()), width=Pt(40), height=Pt(34))
    if mode != "plain":
        link = OxmlElement("w:hyperlink")
        target = NON_HTTP_TARGET if mode == "non-http" else TARGET
        link.set(qn("r:id"), doc.part.relate_to(target, RT.HYPERLINK, is_external=True))
        if mode == "mixed":
            link.append(para.add_run("Caption")._r)
        link.append(picture._r)
        para._p.append(link)
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, mode):
    before, image, after = Document(BytesIO(data)).paragraphs
    assert [before.text, image.text, after.text] == [
        "Before", "Caption" if mode == "mixed" else "", "After",
    ]
    embedded = "{http://schemas.openxmlformats.org/drawingml/2006/main}blip"
    with ZipFile(BytesIO(data)) as package:
        body = ET.fromstring(package.read(MAIN)).find(f"{W}body")
        blip, = body[1].iter(embedded)
        rels = ET.fromstring(package.read(MAIN_RELS))
        resource, = rels.findall(f"{REL}Relationship[@Id='{blip.get(qn('r:embed'))}']")
        assert resource.get("Type") == RT.IMAGE
        assert package.read("word/" + resource.get("Target")) == bitmap()
        if mode == "plain":
            assert not image.hyperlinks and body[1].find(f"{W}r/{W}drawing") is not None
        else:
            link, = image.hyperlinks
            target = NON_HTTP_TARGET if mode == "non-http" else TARGET
            assert link.url == target
            hyperlink = body[1].find(f"{W}hyperlink")
            outside, = rels.findall(f"{REL}Relationship[@Id='{hyperlink.get(qn('r:id'))}']")
            assert outside.get("Type") == RT.HYPERLINK
            assert outside.get("TargetMode") == "External"
            assert outside.get("Target") == target
            assert hyperlink.find(f"{W}r/{W}drawing") is not None


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-hyperlink-picture-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Picture hyperlink fixtures reproduce with independent image and hyperlink relationships.")
