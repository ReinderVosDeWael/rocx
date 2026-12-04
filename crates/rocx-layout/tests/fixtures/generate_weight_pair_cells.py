"""Generate independent DOCX controls for the guarded mixed-weight cell profile."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.enum.text import WD_ALIGN_PARAGRAPH
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_fixed_grid_tables import generate as fixed_grid
from generate_default_table_margins import DEFAULT, margins as read_margins
from generate_keep_next import deterministic_docx
from generate_weight_pair_controls import MAIN, node

DIR = Path(__file__).resolve().parent
WEIGHTS = {"regular": None, "off": "off", "bold": "1"}


def generate(weight, centered=False, look=False, margins=None, rows=None):
    doc = Document(BytesIO(fixed_grid()))
    doc.core_properties.title = "Pinned mixed-weight table cell (#50)"
    doc.sections[0].page_width = Twips(3000)
    doc.sections[0].page_height = Twips(1160 if rows is not None else 2600)
    defaults = node("docDefaults")
    run_default = node("rPrDefault")
    props = node("rPr")
    props.append(node("rFonts", ascii="DejaVu Sans", hAnsi="DejaVu Sans"))
    run_default.append(props)
    defaults.append(run_default)
    doc.styles.element.insert(0, defaults)

    table, = doc.tables
    widths = (1770, 800)
    table._tbl.tblPr.find(qn("w:tblW")).set(qn("w:w"), str(sum(widths)))
    for column, width in zip(table.columns, widths):
        column.width = Twips(width)
    for row in table.rows:
        if rows == "omitted":
            row._tr.remove(row._tr.trPr)
        for cell, width in zip(row.cells, widths):
            cell.width = Twips(width)
    if look:
        table._tbl.tblPr.append(node("tblLook", val="04A0", firstRow="1", lastRow="0",
                                     firstColumn="1", lastColumn="0", noHBand="0", noVBand="1"))
    if margins is not None:
        props = table._tbl.tblPr
        direct = props.find(qn("w:tblCellMar"))
        if margins == "inherited":
            props.remove(direct)
        else:
            for side, value in DEFAULT.items():
                direct.find(qn(f"w:{side}")).set(qn("w:w"), value)

    p = table.cell(0, 0).paragraphs[0]
    p.clear()
    p.add_run("Go ")
    run = p.add_run("Office")
    if weight is not None:
        run._r.get_or_add_rPr().append(node("b", val=weight))
    p.add_run(" now")
    if centered:
        doc.paragraphs[0].alignment = WD_ALIGN_PARAGRAPH.CENTER
    return deterministic_docx(doc)


def verify(samples):
    regular = samples["regular"]
    for name, data in samples.items():
        doc = Document(BytesIO(data))
        assert [p.text for p in doc.paragraphs] == ["Before", "After"]
        table, = doc.tables
        assert not table.autofit and len(table.rows) == 2
        assert [c.width.twips for c in table.columns] == [1770, 800]
        assert [[c.text for c in row.cells] for row in table.rows] == [
            ["Go Office now", "Right"],
            ["Left", "End"],
        ]
        assert all(len(c.paragraphs) == 1 for row in table.rows for c in row.cells)
        assert all(row._tr.trPr.find(qn("w:cantSplit")) is not None for row in table.rows)
        runs = table.cell(0, 0).paragraphs[0].runs
        assert [r.text for r in runs] == ["Go ", "Office", " now"]
        assert [r.bold for r in runs] == [
            None, {"regular": None, "off": False, "bold": True}[name], None
        ]
        with ZipFile(BytesIO(regular)) as a, ZipFile(BytesIO(data)) as b:
            assert b.testzip() is None and a.namelist() == b.namelist()
            assert [n for n in a.namelist() if a.read(n) != b.read(n)] == (
                [] if name == "regular" else [MAIN]
            )
            if name != "regular":
                xml = b.read(MAIN)
                prop = f'<w:rPr><w:b w:val="{WEIGHTS[name]}"/></w:rPr>'.encode()
                assert xml.count(prop) == 1 and xml.replace(prop, b"") == a.read(MAIN)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    samples = {name: generate(weight) for name, weight in WEIGHTS.items()}
    verify(samples)
    for name, data in samples.items():
        path = DIR / f"physical-weight-cell-{name}.docx"
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data, path
    kept, omitted = (generate("1", centered=True, look=True, margins="inherited", rows=mode)
                     for mode in ("kept", "omitted"))
    with ZipFile(BytesIO(kept)) as a, ZipFile(BytesIO(omitted)) as b:
        assert a.namelist() == b.namelist()
        assert [n for n in a.namelist() if a.read(n) != b.read(n)] == [MAIN]
        props = b"<w:trPr><w:cantSplit/></w:trPr>"
        assert a.read(MAIN).count(props) == 2 and a.read(MAIN).replace(props, b"") == b.read(MAIN)
    for name, data in (("kept-rows", kept), ("omitted-rows", omitted)):
        path = DIR / f"physical-weight-cell-{name}.docx"
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data, path
    centered = generate("1", centered=True)
    assert Document(BytesIO(centered)).paragraphs[0].alignment == WD_ALIGN_PARAGRAPH.CENTER
    with ZipFile(BytesIO(samples["bold"])) as a, ZipFile(BytesIO(centered)) as b:
        assert a.namelist() == b.namelist()
        assert [n for n in a.namelist() if a.read(n) != b.read(n)] == [MAIN]
        props = b'<w:pPr><w:jc w:val="center"/></w:pPr>'
        assert b.read(MAIN).count(props) == 1
        assert b.read(MAIN).replace(props, b"") == a.read(MAIN)
    path = DIR / "physical-weight-cell-centered.docx"
    if args.generate:
        path.write_bytes(centered)
    assert path.read_bytes() == centered, path
    looked = generate("1", centered=True, look=True)
    with ZipFile(BytesIO(centered)) as a, ZipFile(BytesIO(looked)) as b:
        assert a.namelist() == b.namelist()
        assert [n for n in a.namelist() if a.read(n) != b.read(n)] == [MAIN]
        start = b.read(MAIN).index(b"<w:tblLook ")
        stop = b.read(MAIN).index(b"/>", start) + 2
        assert b.read(MAIN)[:start] + b.read(MAIN)[stop:] == a.read(MAIN)
    path = DIR / "physical-weight-cell-look.docx"
    if args.generate:
        path.write_bytes(looked)
    assert path.read_bytes() == looked, path
    direct, inherited = (generate("1", centered=True, look=True, margins=mode)
                         for mode in ("direct", "inherited"))
    with ZipFile(BytesIO(direct)) as a, ZipFile(BytesIO(inherited)) as b:
        assert a.namelist() == b.namelist()
        assert [n for n in a.namelist() if a.read(n) != b.read(n)] == [MAIN]
        start = a.read(MAIN).index(b"<w:tblCellMar>")
        stop = a.read(MAIN).index(b"</w:tblCellMar>", start) + len(b"</w:tblCellMar>")
        assert a.read(MAIN)[:start] + a.read(MAIN)[stop:] == b.read(MAIN)
    for name, data in (("direct-margins", direct), ("inherited-margins", inherited)):
        doc = Document(BytesIO(data))
        style = doc.styles["Normal Table"].element
        assert read_margins(style.find(f"{qn('w:tblPr')}/{qn('w:tblCellMar')}")) == DEFAULT
        path = DIR / f"physical-weight-cell-{name}.docx"
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data, path
    print("Mixed-weight cell controls are reproducible and differ only at direct bold.")


if __name__ == "__main__":
    main()
