"""Generate and independently verify the fixed-grid body table fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_keep_next import W, base_document, deterministic_docx

FIXTURE = Path(__file__).with_name("physical-fixed-grid-table.docx")
CELL_TEXT = (("Alpha Delta", "Right"), ("Left", "End"))


def generate():
    doc = base_document("Fixed-grid body table fixture (#115)")
    doc.sections[0].page_width = Twips(2200)
    doc.add_paragraph("Before")
    table = doc.add_table(rows=2, cols=2)
    table.autofit = False
    props = table._tbl.tblPr
    props.remove(props.find(qn("w:tblLook")))
    width = props.find(qn("w:tblW"))
    width.set(qn("w:type"), "dxa")
    width.set(qn("w:w"), "1600")
    margins = OxmlElement("w:tblCellMar")
    for side in ("top", "left", "bottom", "right"):
        margin = OxmlElement(f"w:{side}")
        margin.set(qn("w:type"), "dxa")
        margin.set(qn("w:w"), "40")
        margins.append(margin)
    props.append(margins)
    for column in table.columns:
        column.width = Twips(800)
    for row, texts in zip(table.rows, CELL_TEXT):
        row._tr.get_or_add_trPr().append(OxmlElement("w:cantSplit"))
        for cell, text in zip(row.cells, texts):
            cell.width = Twips(800)
            cell.paragraphs[0].add_run(text)
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "After"]
    table, = doc.tables
    assert not table.autofit
    assert [c.width.twips for c in table.columns] == [800, 800]
    assert tuple(tuple(c.text for c in row.cells) for row in table.rows) == CELL_TEXT
    assert all(c.width.twips == 800 for row in table.rows for c in row.cells)
    assert (doc.sections[0].page_width.twips, doc.sections[0].page_height.twips) == (2200, 1250)
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
    assert [node.tag for node in body] == [f"{W}{name}" for name in ("p", "tbl", "p", "sectPr")]
    props, grid, *rows = body[1]
    assert [n.tag for n in props] == [f"{W}{name}" for name in ("tblW", "tblLayout", "tblCellMar")]
    assert props[0].attrib == {f"{W}type": "dxa", f"{W}w": "1600"}
    assert props[1].attrib == {f"{W}type": "fixed"}
    assert [n.tag for n in props[2]] == [f"{W}{name}" for name in ("top", "left", "bottom", "right")]
    assert all(n.attrib == {f"{W}type": "dxa", f"{W}w": "40"} for n in props[2])
    assert [n.attrib for n in grid] == [{f"{W}w": "800"}] * 2
    for row, texts in zip(rows, CELL_TEXT):
        assert [n.tag for n in row] == [f"{W}trPr", f"{W}tc", f"{W}tc"]
        assert [n.tag for n in row[0]] == [f"{W}cantSplit"] and not row[0][0].attrib
        for cell, text in zip(row[1:], texts):
            assert [n.tag for n in cell] == [f"{W}tcPr", f"{W}p"]
            assert [n.tag for n in cell[0]] == [f"{W}tcW"]
            assert cell[0][0].attrib == {f"{W}type": "dxa", f"{W}w": "800"}
            assert cell[1].find(f"{W}r/{W}t").text == text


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
    print("Fixture OK: fixed-size unmerged cells, unsplittable rows, reproducible ZIP")
