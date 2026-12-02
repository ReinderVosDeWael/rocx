"""Generate and verify matched direct, inherited and override cell margins."""

import argparse
from io import BytesIO
from pathlib import Path
import re
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_fixed_grid_tables import CELL_TEXT, generate as fixed_grid
from generate_keep_next import deterministic_docx

HERE = Path(__file__).parent
MAIN = "word/document.xml"
STYLES = "word/styles.xml"
DEFAULT = {"top": "0", "left": "108", "bottom": "0", "right": "108"}
OVERRIDE = dict.fromkeys(DEFAULT, "40")


def generate(variant):
    doc = Document(BytesIO(fixed_grid()))
    doc.core_properties.title = "Fixed-grid default table cell margins (#50)"
    doc.sections[0].page_height = Twips(2000)
    table, = doc.tables
    props = table._tbl.tblPr
    direct = props.find(qn("w:tblCellMar"))
    if variant == "inherited":
        props.remove(direct)
    elif variant == "direct":
        for side, value in DEFAULT.items():
            direct.find(qn(f"w:{side}")).set(qn("w:w"), value)
    return deterministic_docx(doc)


def parts(data):
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        return {name: package.read(name) for name in package.namelist()}


def margins(node):
    assert all(side.get(qn("w:type")) == "dxa" for side in node)
    return {side.tag.rsplit("}", 1)[-1]: side.get(qn("w:w")) for side in node}


def strip_margins(data):
    return re.sub(rb"<w:tblCellMar>.*?</w:tblCellMar>", b"", data, count=1)


def verify(fixtures, preview=None):
    direct, inherited, override = (parts(fixtures[name]) for name in ("direct", "inherited", "override"))
    assert direct.keys() == inherited.keys() == override.keys()
    assert [name for name in direct if direct[name] != inherited[name]] == [MAIN]
    assert [name for name in direct if direct[name] != override[name]] == [MAIN]
    assert strip_margins(direct[MAIN]) == inherited[MAIN] == strip_margins(override[MAIN])
    for variant, data in fixtures.items():
        doc = Document(BytesIO(data))
        assert [p.text for p in doc.paragraphs] == ["Before", "After"]
        table, = doc.tables
        assert not table.autofit and table._tbl.tblPr.find(qn("w:tblStyle")) is None
        assert [column.width.twips for column in table.columns] == [800, 800]
        assert tuple(tuple(cell.text for cell in row.cells) for row in table.rows) == CELL_TEXT
        assert all(cell.width.twips == 800 for row in table.rows for cell in row.cells)
        assert all(row._tr.trPr.find(qn("w:cantSplit")) is not None for row in table.rows)
        props = table._tbl.tblPr.find(qn("w:tblCellMar"))
        if variant == "inherited":
            assert props is None
        else:
            assert margins(props) == (DEFAULT if variant == "direct" else OVERRIDE)
        style = doc.styles["Normal Table"].element
        assert style.get(qn("w:styleId")) == "TableNormal" and style.get(qn("w:default")) == "1"
        assert all(style.find(qn(f"w:{name}")) is None for name in ("basedOn", "tblStylePr"))
        assert margins(style.find(f"{qn('w:tblPr')}/{qn('w:tblCellMar')}")) == DEFAULT
    if preview is not None:
        edited = parts(preview)
        assert edited.keys() == inherited.keys()
        assert [name for name in inherited if inherited[name] != edited[name]] == [MAIN]
        table = rb"<w:tbl>.*?</w:tbl>"
        assert re.search(table, inherited[MAIN], re.S)[0] == re.search(table, edited[MAIN], re.S)[0]
        assert edited[STYLES] == inherited[STYLES]
        assert [p.text for p in Document(BytesIO(preview)).paragraphs] == ["Before", "Af!ter"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    parser.add_argument("--preview", type=Path)
    args = parser.parse_args()
    fixtures = {variant: generate(variant) for variant in ("direct", "inherited", "override")}
    verify(fixtures, args.preview.read_bytes() if args.preview else None)
    for variant, data in fixtures.items():
        path = HERE / f"physical-table-margins-{variant}.docx"
        if args.generate:
            path.write_bytes(data)
        else:
            assert path.read_bytes() == data, f"{path} differs from independent regeneration"
    print("Fixture set OK: only direct cell margins differ; fixed grid and default style match")
