"""Generate a matched no-look, inert-look and conditional table-style set."""

import argparse
from io import BytesIO
from pathlib import Path
import re
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from lxml import etree

from generate_keep_next import deterministic_docx
from generate_repeated_table_headers import generate as repeated_headers

HERE = Path(__file__).parent
MAIN = "word/document.xml"
STYLES = "word/styles.xml"
LOOK = {
    "firstColumn": "1", "firstRow": "1", "lastColumn": "0", "lastRow": "0",
    "noHBand": "0", "noVBand": "1", "val": "04A0",
}


def generate(variant):
    doc = Document(BytesIO(repeated_headers()))
    doc.core_properties.title = "Guarded table look with a span and a repeating header (#50)"
    table, = doc.tables
    table.cell(2, 0).merge(table.cell(2, 1)).text = "End"
    if variant != "control":
        look = OxmlElement("w:tblLook")
        for name, value in LOOK.items():
            look.set(qn(f"w:{name}"), value)
        look.append(etree.Comment("retain this look markup"))
        table._tbl.tblPr.append(look)
    if variant == "conditional":
        conditional = OxmlElement("w:tblStylePr")
        conditional.set(qn("w:type"), "firstCol")
        prop = OxmlElement("w:rPr")
        size = OxmlElement("w:sz")
        size.set(qn("w:val"), "40")
        prop.append(size)
        conditional.append(prop)
        doc.styles["Normal Table"].element.append(conditional)
    return deterministic_docx(doc)


def parts(data):
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        return {name: package.read(name) for name in package.namelist()}


def verify(fixtures, preview=None):
    control, inert, conditional = (parts(fixtures[name]) for name in ("control", "inert", "conditional"))
    assert control.keys() == inert.keys() == conditional.keys()
    assert [name for name in control if control[name] != inert[name]] == [MAIN]
    assert [name for name in inert if inert[name] != conditional[name]] == [STYLES]
    raw_look, = re.findall(rb"<w:tblLook\b.*?</w:tblLook>", inert[MAIN], re.S)
    assert inert[MAIN].replace(raw_look, b"", 1) == control[MAIN]
    for variant, data in fixtures.items():
        doc = Document(BytesIO(data))
        assert [p.text for p in doc.paragraphs] == ["Before", "After"]
        table, = doc.tables
        assert not table.autofit
        assert [column.width.twips for column in table.columns] == [800, 800]
        assert [tuple(cell.text for cell in row.cells) for row in table.rows] == [
            ("Hdr", "Key"), ("One", "A"), ("End", "End"),
        ]
        assert table._tbl.tblPr.find(qn("w:tblStyle")) is None
        assert table.rows[0]._tr.trPr.find(qn("w:tblHeader")) is not None
        assert table.rows[2]._tr.tc_lst[0].grid_span == 2
        look = table._tbl.tblPr.find(qn("w:tblLook"))
        if variant == "control":
            assert look is None
        else:
            assert dict(look.attrib) == {qn(f"w:{name}"): value for name, value in LOOK.items()}
        style = doc.styles["Normal Table"].element
        assert style.get(qn("w:default")) == "1" and style.find(qn("w:basedOn")) is None
        special = style.find(qn("w:tblStylePr"))
        if variant == "conditional":
            assert special.get(qn("w:type")) == "firstCol"
            assert special.find(f"{qn('w:rPr')}/{qn('w:sz')}").get(qn("w:val")) == "40"
        else:
            assert special is None
    if preview is not None:
        edited = parts(preview)
        assert edited.keys() == inert.keys()
        assert [name for name in inert if inert[name] != edited[name]] == [MAIN]
        table = rb"<w:tbl>.*?</w:tbl>"
        assert re.search(table, inert[MAIN], re.S)[0] == re.search(table, edited[MAIN], re.S)[0]
        assert [p.text for p in Document(BytesIO(preview)).paragraphs] == ["Before", "Af!ter"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    parser.add_argument("--preview", type=Path)
    args = parser.parse_args()
    fixtures = {variant: generate(variant) for variant in ("control", "inert", "conditional")}
    verify(fixtures, args.preview.read_bytes() if args.preview else None)
    for variant, data in fixtures.items():
        path = HERE / f"physical-table-look-{variant}.docx"
        if args.generate:
            path.write_bytes(data)
        else:
            assert path.read_bytes() == data, f"{path} differs from independent regeneration"
    print("Fixture set OK: look-only and style-only controls, fixed grid, span and repeated header")
