"""Generate and verify the guarded horizontal table span fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document

from generate_fixed_grid_tables import W, deterministic_docx, generate as rectangular_table

FIXTURE = Path(__file__).with_name("physical-horizontal-table-span.docx")


def generate():
    doc = Document(BytesIO(rectangular_table()))
    doc.core_properties.title = "Horizontal fixed-grid table span fixture (#117)"
    row = doc.tables[0].rows[0]
    merged = row.cells[0].merge(row.cells[1])
    merged.text = "Alpha Delta"
    return deterministic_docx(doc)


def verify(data):
    doc = Document(BytesIO(data))
    table, = doc.tables
    assert [p.text for p in doc.paragraphs] == ["Before", "After"]
    assert [column.width.twips for column in table.columns] == [800, 800]
    assert [cell.text for cell in table.rows[0].cells] == ["Alpha Delta", "Alpha Delta"]
    assert table.rows[0].cells[0].width.twips == 1600
    assert [cell.text for cell in table.rows[1].cells] == ["Left", "End"]
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        table = ET.fromstring(package.read("word/document.xml")).find(f".//{W}tbl")
    first, second = table.findall(f"{W}tr")
    cell, = first.findall(f"{W}tc")
    props = cell.find(f"{W}tcPr")
    assert [child.tag for child in props] == [f"{W}tcW", f"{W}gridSpan"]
    assert props[0].attrib == {f"{W}w": "1600", f"{W}type": "dxa"}
    assert props[1].attrib == {f"{W}val": "2"}
    assert [p.find(f"{W}r/{W}t").text for p in cell.findall(f"{W}p")] == ["Alpha Delta"]
    assert len(second.findall(f"{W}tc")) == 2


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
    print("Fixture OK: one physical cell spans two columns; reproducible ZIP")
