"""Generate and verify a fixed-grid table with an explicit minimum row height."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.table import WD_ROW_HEIGHT_RULE
from docx.shared import Twips

from generate_fixed_grid_tables import W, deterministic_docx, generate as rectangular_table

FIXTURE = Path(__file__).with_name("physical-minimum-table-row-height.docx")


def generate():
    doc = Document(BytesIO(rectangular_table()))
    doc.core_properties.title = "Minimum fixed-grid table row height fixture (#123)"
    row = doc.tables[0].rows[1]
    row.height = Twips(700)
    row.height_rule = WD_ROW_HEIGHT_RULE.AT_LEAST
    return deterministic_docx(doc)


def verify(data):
    doc = Document(BytesIO(data))
    first, second = doc.tables[0].rows
    assert first.height is None
    assert second.height.twips == 700 and second.height_rule == WD_ROW_HEIGHT_RULE.AT_LEAST
    assert [p.text for p in doc.paragraphs] == ["Before", "After"]
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        table = ET.fromstring(package.read("word/document.xml")).find(f".//{W}tbl")
    first, second = table.findall(f"{W}tr")
    assert first.find(f"{W}trPr/{W}trHeight") is None
    height = second.find(f"{W}trPr/{W}trHeight")
    assert height.attrib == {f"{W}val": "700", f"{W}hRule": "atLeast"}
    assert second.find(f"{W}trPr/{W}cantSplit") is not None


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
    print("Fixture OK: direct positive minimum row height; reproducible ZIP")
