"""Generate and independently read back the direct justification fixture pair."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.text import WD_ALIGN_PARAGRAPH
from docx.shared import Twips

from generate_keep_next import W, base_document, deterministic_docx

TEXT = "one two six nine seven four five blue red tan\nFinal words"
FIXTURES = {
    "physical-justification.docx": (WD_ALIGN_PARAGRAPH.JUSTIFY, "both"),
    "physical-justification-left.docx": (WD_ALIGN_PARAGRAPH.LEFT, "left"),
}


def generate(alignment):
    doc = base_document("Direct justification fixture (#41)")
    doc.sections[0].page_width = Twips(2300)
    doc.sections[0].page_height = Twips(680)
    paragraph = doc.add_paragraph(TEXT)
    paragraph.alignment = alignment
    paragraph.paragraph_format.first_line_indent = Twips(200)
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(fixtures):
    for name, (alignment, token) in FIXTURES.items():
        data = fixtures[name]
        doc = Document(BytesIO(data))
        assert [p.text for p in doc.paragraphs] == [TEXT, "After"]
        assert doc.paragraphs[0].alignment == alignment
        assert doc.paragraphs[0].paragraph_format.first_line_indent.twips == 200
        assert doc.styles["Normal"].font.size.pt == 12
        section = doc.sections[0]
        assert (section.page_width.twips, section.left_margin.twips,
                 section.right_margin.twips) == (2300, 200, 200)
        assert (section.page_height.twips, section.top_margin.twips,
                section.bottom_margin.twips) == (680, 200, 200)
        with ZipFile(BytesIO(data)) as package:
            assert package.testzip() is None
            body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
            assert [element.tag for element in body] == [f"{W}p", f"{W}p", f"{W}sectPr"]
            paragraph = body[0]
            assert paragraph.find(f"{W}pPr/{W}jc").get(f"{W}val") == token
            assert paragraph.find(f"{W}pPr/{W}ind").get(f"{W}firstLine") == "200"
            assert len(paragraph.findall(f".//{W}br")) == 1
            assert [node.text for node in paragraph.findall(f".//{W}t")] == TEXT.split("\n")
    both, left = fixtures.values()
    with ZipFile(BytesIO(both)) as a, ZipFile(BytesIO(left)) as b:
        assert a.namelist() == b.namelist()
        main = "word/document.xml"
        assert {name for name in a.namelist() if a.read(name) != b.read(name)} == {main}
        xml = a.read(main)
        assert xml.count(b'w:val="both"') == 1
        assert xml.replace(b'w:val="both"', b'w:val="left"', 1) == b.read(main)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    fixtures = {name: generate(alignment) for name, (alignment, _) in FIXTURES.items()}
    verify(fixtures)
    for name, data in fixtures.items():
        path = Path(__file__).with_name(name)
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{name} differs from independent regeneration\n")
    print("Fixtures OK: readback, package comparison, deterministic regeneration")
