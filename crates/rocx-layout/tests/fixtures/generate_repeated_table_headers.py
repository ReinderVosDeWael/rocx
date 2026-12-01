"""Generate and verify the independent repeated table header fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.shared import Twips

from generate_fixed_grid_tables import generate as rectangular_table
from generate_keep_next import W, deterministic_docx

FIXTURE = Path(__file__).with_name("physical-repeated-table-headers.docx")
CELL_TEXT = (("Hdr", "Key"), ("One", "A"), ("End", "B"))


def generate():
    doc = Document(BytesIO(rectangular_table()))
    doc.core_properties.title = "Repeated fixed-grid table header fixture (#119)"
    table, = doc.tables
    table.add_row()._tr.get_or_add_trPr().append(OxmlElement("w:cantSplit"))
    table.rows[0]._tr.get_or_add_trPr().append(OxmlElement("w:tblHeader"))
    for row, texts in zip(table.rows, CELL_TEXT):
        for cell, text in zip(row.cells, texts):
            cell.width = Twips(800)
            cell.text = text
    return deterministic_docx(doc)


def verify(data):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "After"]
    section, = doc.sections
    assert (section.page_width.twips, section.page_height.twips) == (2200, 1250)
    assert (
        section.top_margin.twips,
        section.right_margin.twips,
        section.bottom_margin.twips,
        section.left_margin.twips,
    ) == (200, 200, 200, 200)
    assert doc.styles["Normal"].font.size.pt == 12
    table, = doc.tables
    assert not table.autofit
    assert [column.width.twips for column in table.columns] == [800, 800]
    assert tuple(tuple(cell.text for cell in row.cells) for row in table.rows) == CELL_TEXT
    assert all(cell.width.twips == 800 for row in table.rows for cell in row.cells)

    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
    assert [node.tag for node in body] == [f"{W}{n}" for n in ("p", "tbl", "p", "sectPr")]
    before, table, after, section = body
    verify_plain_paragraph(before, "Before")
    verify_plain_paragraph(after, "After")
    size = section.find(f"{W}pgSz")
    assert (size.get(f"{W}w"), size.get(f"{W}h")) == ("2200", "1250")
    margins = section.find(f"{W}pgMar")
    assert [margins.get(f"{W}{side}") for side in ("top", "right", "bottom", "left")] == ["200"] * 4
    props, grid, *rows = table
    assert props.tag == f"{W}tblPr"
    assert [node.tag for node in props] == [f"{W}{n}" for n in ("tblW", "tblLayout", "tblCellMar")]
    assert props[0].attrib == {f"{W}type": "dxa", f"{W}w": "1600"}
    assert props[1].attrib == {f"{W}type": "fixed"}
    assert [node.tag for node in props[2]] == [f"{W}{n}" for n in ("top", "left", "bottom", "right")]
    assert all(node.attrib == {f"{W}type": "dxa", f"{W}w": "40"} for node in props[2])
    assert grid.tag == f"{W}tblGrid"
    assert [node.tag for node in grid] == [f"{W}gridCol"] * 2
    assert [node.attrib for node in grid] == [{f"{W}w": "800"}] * 2
    assert len(rows) == len(CELL_TEXT)
    for index, (row, texts) in enumerate(zip(rows, CELL_TEXT)):
        assert row.tag == f"{W}tr"
        assert [node.tag for node in row] == [f"{W}trPr", f"{W}tc", f"{W}tc"]
        expected = [f"{W}cantSplit", f"{W}tblHeader"] if index == 0 else [f"{W}cantSplit"]
        assert [node.tag for node in row[0]] == expected
        assert all(not node.attrib and len(node) == 0 for node in row[0])
        for cell, text in zip(row[1:], texts):
            assert [node.tag for node in cell] == [f"{W}tcPr", f"{W}p"]
            width, = cell[0]
            assert width.tag == f"{W}tcW"
            assert width.attrib == {f"{W}type": "dxa", f"{W}w": "800"}
            verify_plain_paragraph(cell[1], text)


def verify_plain_paragraph(paragraph, text):
    run, = paragraph
    node, = run
    assert run.tag == f"{W}r"
    assert node.tag == f"{W}t" and node.text == text and len(node) == 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    generated = generate()
    verify(generated)
    if args.generate:
        FIXTURE.write_bytes(generated)
    else:
        saved = FIXTURE.read_bytes()
        verify(saved)
        if generated != saved:
            parser.exit(1, "Fixture bytes differ from an independent regeneration\n")
    print("Fixture OK: one leading repeating header, two data rows, reproducible ZIP")
