"""Generate and verify the independent splittable table-row fixture pair."""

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

FIXTURES = {
    "physical-table-row-fragments.docx": "D",
    "physical-table-row-fragments-alt.docx": "E",
}


def generate(last):
    doc = base_document("Physical table row fragments (#154)")
    doc.sections[0].page_width = Twips(2200)
    doc.sections[0].page_height = Twips(1300)
    doc.add_paragraph("Before")
    table = doc.add_table(rows=1, cols=2)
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
        margin.set(qn("w:w"), "0")
        margins.append(margin)
    props.append(margins)
    for column in table.columns:
        column.width = Twips(800)
    row = table.rows[0]
    split = OxmlElement("w:cantSplit")
    split.set(qn("w:val"), "0")
    row._tr.get_or_add_trPr().append(split)
    for cell, text in zip(row.cells, (f"A\nB\nC\n{last}", "X\nZ")):
        cell.width = Twips(800)
        cell.paragraphs[0].add_run(text)
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, last):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "After"]
    assert doc.styles["Normal"].font.size.pt == 12
    section, = doc.sections
    assert (section.page_width.twips, section.page_height.twips) == (2200, 1300)
    assert (section.top_margin.twips, section.bottom_margin.twips) == (200, 200)
    assert (section.left_margin.twips, section.right_margin.twips) == (200, 200)
    table, = doc.tables
    assert not table.autofit and [c.width.twips for c in table.columns] == [800, 800]
    row, = table.rows
    assert [c.width.twips for c in row.cells] == [800, 800]
    assert [c.text for c in row.cells] == [f"A\nB\nC\n{last}", "X\nZ"]
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
    assert [n.tag for n in body] == [f"{W}{n}" for n in ("p", "tbl", "p", "sectPr")]
    assert [body[i].find(f"{W}r/{W}t").text for i in (0, 2)] == ["Before", "After"]
    props, grid, row = body[1]
    assert [n.tag for n in props] == [f"{W}{n}" for n in ("tblW", "tblLayout", "tblCellMar")]
    assert props[0].attrib == {f"{W}type": "dxa", f"{W}w": "1600"}
    assert props[1].attrib == {f"{W}type": "fixed"}
    assert [n.tag for n in props[2]] == [f"{W}{n}" for n in ("top", "left", "bottom", "right")]
    assert all(n.attrib == {f"{W}type": "dxa", f"{W}w": "0"} for n in props[2])
    assert [n.attrib for n in grid] == [{f"{W}w": "800"}] * 2
    assert [n.tag for n in row] == [f"{W}trPr", f"{W}tc", f"{W}tc"]
    assert [n.tag for n in row[0]] == [f"{W}cantSplit"]
    assert row[0][0].attrib == {f"{W}val": "0"}
    for cell, letters in zip(row[1:], (("A", "B", "C", last), ("X", "Z"))):
        assert [n.tag for n in cell] == [f"{W}tcPr", f"{W}p"]
        assert [n.tag for n in cell[0]] == [f"{W}tcW"]
        assert cell[0][0].attrib == {f"{W}type": "dxa", f"{W}w": "800"}
        assert len(cell[1]) == 1 and cell[1][0].tag == f"{W}r"
        run = cell[1][0]
        assert [n.tag for n in run] == [f"{W}t" if i % 2 == 0 else f"{W}br" for i in range(2 * len(letters) - 1)]
        assert tuple(n.text for n in run[::2]) == letters
    assert body[-1].find(f"{W}pgSz").get(f"{W}h") == "1300"
    assert body[-1].find(f"{W}pgMar").get(f"{W}top") == "200"
    assert body[-1].find(f"{W}pgMar").get(f"{W}bottom") == "200"


def verify_pair(fixtures):
    original, alternate = fixtures.values()
    with ZipFile(BytesIO(original)) as old, ZipFile(BytesIO(alternate)) as new:
        assert old.namelist() == new.namelist()
        main = "word/document.xml"
        assert {p for p in old.namelist() if old.read(p) != new.read(p)} == {main}
        xml = old.read(main)
        assert xml.count(b"<w:t>D</w:t>") == 1
        assert xml.replace(b"<w:t>D</w:t>", b"<w:t>E</w:t>") == new.read(main)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    fixtures = {name: generate(last) for name, last in FIXTURES.items()}
    for name, data in fixtures.items():
        verify(data, FIXTURES[name])
        path = Path(__file__).with_name(name)
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{name} differs from independent regeneration\n")
    verify_pair(fixtures)
    print("Fixtures OK: splittable row, raw XML, independent readback, reproducible ZIP and one-letter difference")
