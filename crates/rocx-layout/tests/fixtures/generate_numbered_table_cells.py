"""Exercise numbered read-only cells across pages, with a separate body counter."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_decimal_lists import add
from generate_fixed_grid_tables import CELL_TEXT, generate as generate_table
from generate_keep_next import deterministic_docx

HERE = Path(__file__).resolve().parent


def add_reference(paragraph, num_id):
    num = paragraph._p.get_or_add_pPr().get_or_add_numPr()
    num.get_or_add_ilvl().val = 0
    num.get_or_add_numId().val = num_id


def generate(shared):
    doc = Document(BytesIO(generate_table()))
    numbering = doc.part.numbering_part.element
    for node in list(numbering):
        numbering.remove(node)
    abstract = add(numbering, "abstractNum", abstractNumId=0)
    add(abstract, "multiLevelType", val="singleLevel")
    level = add(abstract, "lvl", ilvl=0)
    for field, value in (("start", 4), ("numFmt", "decimal"), ("suff", "tab"),
                         ("lvlText", "%1."), ("lvlJc", "left")):
        add(level, field, val=value)
    props = add(level, "pPr")
    add(add(props, "tabs"), "tab", val="num", pos=280)
    add(props, "ind", left=280, hanging=280)
    for num_id in (7, 8, 9):
        add(add(numbering, "num", numId=num_id), "abstractNumId", val=0)
    table, = doc.tables
    doc.sections[0].page_width = Twips(2600)
    table._tbl.tblPr.find(qn("w:tblW")).set(qn("w:w"), "2200")
    for column in table.columns:
        column.width = Twips(1100)
    for row in table.rows:
        for column, cell in enumerate(row.cells):
            cell.width = Twips(1100)
            add_reference(cell.paragraphs[0], 7 if column == 0 else 8)
    for paragraph in doc.paragraphs:
        add_reference(paragraph, 7 if shared else 9)
    data = deterministic_docx(doc)
    reopened = Document(BytesIO(data))
    assert [p.text for p in reopened.paragraphs] == ["Before", "After"]
    assert tuple(tuple(c.text for c in row.cells) for row in reopened.tables[0].rows) == CELL_TEXT
    assert [p._p.pPr.numPr.numId.val for p in reopened.paragraphs] == [7 if shared else 9] * 2
    assert [c.paragraphs[0]._p.pPr.numPr.numId.val for row in reopened.tables[0].rows for c in row.cells] == [7, 8, 7, 8]
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    separate, shared = generate(False), generate(True)
    with ZipFile(BytesIO(separate)) as before, ZipFile(BytesIO(shared)) as after:
        assert before.namelist() == after.namelist()
        assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/document.xml"]
    for mode, data in (("separate", separate), ("shared", shared)):
        path = HERE / f"physical-numbered-table-cells-{mode}.docx"
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("Numbered table-cell controls reproduce; only body numId changes.")
