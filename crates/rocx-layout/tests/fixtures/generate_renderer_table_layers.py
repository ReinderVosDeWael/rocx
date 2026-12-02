"""Generate and verify the independent mixed table/image SVG paint witness."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt, Twips

from generate_fixed_grid_tables import W, deterministic_docx, generate as rectangular_table
from generate_inline_png import PIXELS, png

FIXTURE = Path(__file__).with_name("physical-renderer-table-layers.docx")


def generate():
    doc = Document(BytesIO(rectangular_table()))
    doc.core_properties.title = "Shared page painter table and image layers (#65)"
    doc.sections[0].page_height = Twips(2000)
    first, second = doc.tables[0].rows
    for column, text in enumerate(("Alpha", "End")):
        first.cells[column].text = text
        second.cells[column].paragraphs[0].clear()
        first.cells[column].merge(second.cells[column])
    minimum = OxmlElement("w:trHeight")
    minimum.set(qn("w:val"), "650")
    minimum.set(qn("w:hRule"), "atLeast")
    first._tr.trPr.append(minimum)
    doc.add_paragraph().add_run().add_picture(BytesIO(png(PIXELS)), width=Pt(12))
    return deterministic_docx(doc)


def verify(data):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "After", ""]
    assert doc.inline_shapes[0].width.pt == 12
    assert [[cell.text for cell in row.cells] for row in doc.tables[0].rows] == [
        ["Alpha", "End"], ["Alpha", "End"],
    ]
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
        assert package.read("word/media/image1.png") == png(PIXELS)
    first, second = body[1].findall(f"{W}tr")
    assert first.find(f"{W}trPr/{W}trHeight").attrib == {f"{W}val": "650", f"{W}hRule": "atLeast"}
    for row, attrs in ((first, {f"{W}val": "restart"}), (second, {})):
        cells = row.findall(f"{W}tc")
        assert len(cells) == 2
        for cell in cells:
            assert cell.find(f"{W}tcPr/{W}vMerge").attrib == attrs
            if row is second:
                assert len(cell.find(f"{W}p")) == 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    generated = generate()
    verify(generated)
    if args.generate:
        FIXTURE.write_bytes(generated)
    elif generated != FIXTURE.read_bytes():
        parser.exit(1, "Fixture bytes differ from an independent regeneration\n")
    print("Fixture OK: body, two covered cells, and embedded PNG")
