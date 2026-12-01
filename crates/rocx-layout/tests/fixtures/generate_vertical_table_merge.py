"""Generate and independently verify the fixed-grid vertical merge fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.shared import Twips

from generate_fixed_grid_tables import W, deterministic_docx, generate as rectangular_table

FIXTURE = Path(__file__).with_name("physical-vertical-table-merge.docx")
PAGE_HEIGHT = 1550
RESTART = "Delta Delta Alpha"


def generate():
    doc = Document(BytesIO(rectangular_table()))
    doc.core_properties.title = "Vertical fixed-grid table merge fixture (#121)"
    doc.sections[0].page_height = Twips(PAGE_HEIGHT)
    first, second = doc.tables[0].rows
    first.cells[0].text = RESTART
    second.cells[0].paragraphs[0].clear()
    first.cells[0].merge(second.cells[0])
    return deterministic_docx(doc)


def tags(element):
    return [child.tag for child in element]


def word_tags(*names):
    return [f"{W}{name}" for name in names]


def verify_plain_paragraph(paragraph, text):
    assert paragraph.tag == f"{W}p" and not paragraph.attrib
    if not text:
        assert len(paragraph) == 0
        return
    assert tags(paragraph) == word_tags("r") and not paragraph[0].attrib
    assert tags(paragraph[0]) == word_tags("t")
    assert paragraph[0][0].text == text and not paragraph[0][0].attrib


def verify(data):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "After"]
    assert doc.styles["Normal"].font.size.pt == 12
    section, = doc.sections
    assert (section.page_width.twips, section.page_height.twips) == (2200, PAGE_HEIGHT)
    table, = doc.tables
    assert tuple(tuple(c.text for c in row.cells) for row in table.rows) == (
        (RESTART, "Right"),
        (RESTART, "End"),
    )

    # python-docx aliases the lower-left logical cell to the restart.
    # Inspect the physical continuation and explicit fixed geometry in XML.
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
    assert tags(body) == word_tags("p", "tbl", "p", "sectPr")
    verify_plain_paragraph(body[0], "Before")
    verify_plain_paragraph(body[2], "After")
    props, grid, first, second = body[1]
    assert tags(body[1]) == word_tags("tblPr", "tblGrid", "tr", "tr")
    assert tags(props) == word_tags("tblW", "tblLayout", "tblCellMar")
    assert props[0].attrib == {f"{W}type": "dxa", f"{W}w": "1600"}
    assert props[1].attrib == {f"{W}type": "fixed"}
    assert tags(props[2]) == word_tags("top", "left", "bottom", "right")
    assert all(n.attrib == {f"{W}type": "dxa", f"{W}w": "40"} for n in props[2])
    assert tags(grid) == word_tags("gridCol", "gridCol")
    assert [n.attrib for n in grid] == [{f"{W}w": "800"}] * 2
    for row, left_text, right_text, merge_attrs in (
        (first, RESTART, "Right", {f"{W}val": "restart"}),
        (second, "", "End", {}),
    ):
        assert tags(row) == word_tags("trPr", "tc", "tc")
        assert tags(row[0]) == word_tags("cantSplit") and not row[0][0].attrib
        for cell, text, merge in ((row[1], left_text, merge_attrs), (row[2], right_text, None)):
            assert tags(cell) == word_tags("tcPr", "p")
            expected_props = ("tcW",) if merge is None else ("tcW", "vMerge")
            assert tags(cell[0]) == word_tags(*expected_props)
            assert cell[0][0].attrib == {f"{W}type": "dxa", f"{W}w": "800"}
            if merge is not None:
                assert cell[0][1].attrib == merge and len(cell[0][1]) == 0
            verify_plain_paragraph(cell[1], text)

    size = body[3].find(f"{W}pgSz")
    assert size.attrib == {f"{W}w": "2200", f"{W}h": str(PAGE_HEIGHT)}
    margins = body[3].find(f"{W}pgMar")
    assert all(margins.get(f"{W}{side}") == "200" for side in ("top", "left", "bottom", "right"))
    assert margins.get(f"{W}gutter") == "0"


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
    print("Fixture OK: one vertical restart, one empty continuation, reproducible ZIP")
