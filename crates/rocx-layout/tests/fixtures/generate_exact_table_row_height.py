"""Generate and independently verify a fitting and a clipping exact-height row."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.table import WD_ROW_HEIGHT_RULE
from docx.shared import Twips

from generate_fixed_grid_tables import CELL_TEXT, W, deterministic_docx, generate as rectangular_table


def generate(height):
    doc = Document(BytesIO(rectangular_table()))
    doc.core_properties.title = "Exact fixed-grid table row height fixture (#50)"
    row = doc.tables[0].rows[1]
    row.height = Twips(height)
    row.height_rule = WD_ROW_HEIGHT_RULE.EXACTLY
    return deterministic_docx(doc)


def verify(data, height):
    doc = Document(BytesIO(data))
    first, second = doc.tables[0].rows
    assert first.height is None
    assert second.height.twips == height and second.height_rule == WD_ROW_HEIGHT_RULE.EXACTLY
    assert [p.text for p in doc.paragraphs] == ["Before", "After"]
    assert tuple(tuple(c.text for c in row.cells) for row in (first, second)) == CELL_TEXT
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        main = package.read("word/document.xml")
        table = ET.fromstring(main).find(f".//{W}tbl")
    first, second = table.findall(f"{W}tr")
    assert first.find(f"{W}trPr/{W}trHeight") is None
    assert second.find(f"{W}trPr/{W}trHeight").attrib == {
        f"{W}val": str(height), f"{W}hRule": "exact",
    }
    assert second.find(f"{W}trPr/{W}cantSplit") is not None


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    fitting, clipping = generate(700), generate(359)
    with ZipFile(BytesIO(fitting)) as first, ZipFile(BytesIO(clipping)) as second:
        assert first.namelist() == second.namelist()
        assert [n for n in first.namelist() if first.read(n) != second.read(n)] == ["word/document.xml"]
        main = first.read("word/document.xml")
        assert main.replace(b'w:val="700" w:hRule="exact"', b'w:val="359" w:hRule="exact"') == second.read("word/document.xml")
    for suffix, height, data in [("", 700, fitting), ("-clip", 359, clipping)]:
        path = Path(__file__).with_name(f"physical-exact-table-row-height{suffix}.docx")
        verify(data, height)
        if args.generate:
            path.write_bytes(data)
        elif data != path.read_bytes():
            parser.exit(1, f"{path.name} differs from an independent regeneration\n")
    print("Fixtures OK: only the direct exact row height differs; reproducible ZIPs")
