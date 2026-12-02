"""Reproduce the fixed-grid row-split default with independent DOCX controls."""

import argparse
from io import BytesIO
import json
from pathlib import Path
import re
import subprocess
from xml.etree import ElementTree as ET

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Pt, Twips

from generate_default_table_margins import DEFAULT, MAIN, margins, parts, strip_margins
from generate_keep_next import deterministic_docx
from generate_table_row_fragments import generate


SHORT_LINES = "i\nn\no\nm"
FONT = Path(__file__).resolve().parents[1] / "fonts/DejaVuSans-subset.ttf"


def make_fixture(mode, direct_margins, mixed=False):
    doc = Document(BytesIO(generate("D")))
    doc.core_properties.title = "Fixed-grid default row-split witness (#50)"
    doc.sections[0].page_height = Twips(1600)
    table, = doc.tables
    props = table._tbl.tblPr
    cell_margins = props.find(qn("w:tblCellMar"))
    if direct_margins:
        for side, value in DEFAULT.items():
            cell_margins.find(qn(f"w:{side}")).set(qn("w:w"), value)
    else:
        props.remove(cell_margins)
    row, = table.rows
    if mode is None:
        row._tr.remove(row._tr.trPr)
    else:
        row._tr.trPr.find(qn("w:cantSplit")).set(qn("w:val"), mode)
    if mixed:
        right, = row.cells[1].paragraphs[0].runs
        right.text = SHORT_LINES
        right.font.size = Pt(8)
    return deterministic_docx(doc)


def verify_package(data, mode, direct, right_text):
    doc = Document(BytesIO(data))
    assert [paragraph.text for paragraph in doc.paragraphs] == ["Before", "After"]
    assert doc.sections[0].page_height.twips == 1600
    table, = doc.tables
    assert not table.autofit and [column.width.twips for column in table.columns] == [800, 800]
    assert table._tbl.tblPr.find(qn("w:tblStyle")) is None
    row, = table.rows
    assert [cell.width.twips for cell in row.cells] == [800, 800]
    assert [cell.text for cell in row.cells] == ["A\nB\nC\nD", right_text]
    assert (row._tr.trPr is None) == (mode is None)
    if mode is not None:
        assert row._tr.trPr.find(qn("w:cantSplit")).get(qn("w:val")) == mode
    right, = row.cells[1].paragraphs[0].runs
    assert right.font.size == (Pt(8) if right_text == SHORT_LINES else None)
    cell_margins = table._tbl.tblPr.find(qn("w:tblCellMar"))
    assert (cell_margins is not None) == direct
    if direct:
        assert margins(cell_margins) == DEFAULT
    style = doc.styles["Normal Table"].element
    assert style.get(qn("w:styleId")) == "TableNormal" and style.get(qn("w:default")) == "1"
    assert all(style.find(qn(f"w:{name}")) is None for name in ("basedOn", "tblStylePr", "trPr"))
    assert margins(style.find(f"{qn('w:tblPr')}/{qn('w:tblCellMar')}")) == DEFAULT


def verify_pairs(fixtures):
    implicit = parts(fixtures["implicit"])

    def compare(first, second, expected):
        assert first.keys() == second.keys()
        assert {key for key in first if first[key] != second[key]} == {MAIN}
        assert expected == second[MAIN]

    for name, mode in (("split-inherited", b"0"), ("keep-inherited", b"1")):
        explicit = parts(fixtures[name])
        row_props = rb'<w:trPr><w:cantSplit w:val="' + mode + rb'"/></w:trPr>'
        assert explicit[MAIN].count(row_props) == 1
        compare(explicit, implicit, explicit[MAIN].replace(row_props, b""))
    for direct, inherited in (("split-direct", "split-inherited"), ("mixed-direct", "mixed-inherited")):
        first = parts(fixtures[direct])
        compare(first, parts(fixtures[inherited]), strip_margins(first[MAIN]))
    mixed = parts(fixtures["mixed-inherited"])
    props = rb'<w:trPr><w:cantSplit w:val="0"/></w:trPr>'
    compare(mixed, parts(fixtures["mixed-implicit"]), mixed[MAIN].replace(props, b""))


def writer_words(directory, paths):
    subprocess.run(
        [
            "soffice", f"-env:UserInstallation={(directory / 'writer-profile').as_uri()}",
            "--headless", "--convert-to", "pdf:writer_pdf_Export", "--outdir", directory,
            *paths,
        ],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    boxes = {}
    for path in paths:
        output = subprocess.check_output(["pdftotext", "-bbox", path.with_suffix(".pdf"), "-"])
        ns = {"p": "http://www.w3.org/1999/xhtml"}
        boxes[path.stem] = [
            {word.text: tuple(float(word.get(key)) for key in ("xMin", "yMin", "xMax", "yMax"))
             for word in page.findall("p:word", ns)}
            for page in ET.fromstring(output).findall(".//p:page", ns)
        ]
        print(path.stem, [sorted(words) for words in boxes[path.stem]])
    assert boxes["implicit"] == boxes["split-inherited"] == boxes["split-direct"]
    assert set("ABCD") & boxes["implicit"][0].keys()
    assert set("ABCD") & boxes["implicit"][1].keys()
    assert not (set("ABCD") & boxes["keep-inherited"][0].keys())
    assert set("ABCD") <= boxes["keep-inherited"][1].keys()
    assert boxes["mixed-implicit"] == boxes["mixed-direct"] == boxes["mixed-inherited"]
    assert set(SHORT_LINES.splitlines()) <= boxes["mixed-direct"][0].keys()
    assert set("ABCD") & boxes["mixed-direct"][1].keys()
    first = boxes["mixed-direct"][0]
    assert 0 < first["n"][1] - first["i"][1] < first["B"][1] - first["A"][1]


def native_rows(examples, paths):
    report = json.loads(subprocess.check_output([examples / "catalog_admission", FONT, *paths]))
    outcomes = {Path(item["artifact"]).stem: item.get("diagnostic", item["status"]) for item in report}
    assert outcomes == {
        "implicit": "body block 1: table row 0: expected explicit row properties",
        "mixed-implicit": "body block 1: table row 0: expected explicit row properties",
        "split-inherited": "body block 1: default table cell margins require unsplittable rows",
        "mixed-inherited": "body block 1: default table cell margins require unsplittable rows",
        "keep-inherited": "supported",
        "split-direct": "supported",
        "mixed-direct": "supported",
    }, outcomes

    def sheets(name):
        path, = (path for path in paths if path.stem == name)
        return json.loads(subprocess.check_output([examples / "next_page_sections", FONT, path]))

    def fragments(pages):
        return [
            [(row["fragment_start"], row["fragment_end"], [len(cell["lines"]) for cell in row["cells"]])
             for row in page["tables"]]
            for page in pages
        ]

    assert fragments(sheets("split-direct")) == [[(0, 3, [3, 2])], [(3, 4, [1, 0])]]
    assert fragments(sheets("keep-inherited")) == [[], [(0, 1, [4, 2])], []]
    mixed = sheets("mixed-direct")
    assert fragments(mixed) == [[(0, 3, [3, 3])], [(3, 4, [1, 1])]]
    # The short cell is stretched to the left cell's advance and 'm'
    # (source scalars 6..7) survives only on sheet two.
    left, right = mixed[0]["tables"][0]["cells"]

    def advance(cell):
        return cell["rows"][1]["top"] - cell["rows"][0]["top"]

    assert advance(right) == advance(left)
    last, = mixed[1]["tables"][0]["cells"][1]["lines"]
    assert (last["start"], last["end"]) == (6, 7)
    print("Native positive/negative row placements and first rejections match")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="scratch output directory")
    parser.add_argument("--writer", action="store_true")
    parser.add_argument("--native-examples", type=Path, help="directory containing the two native oracles")
    args = parser.parse_args()
    directory = args.directory.resolve()
    directory.mkdir(parents=True, exist_ok=True)
    variants = {
        "implicit": (None, False, False),
        "split-inherited": ("0", False, False),
        "split-direct": ("0", True, False),
        "keep-inherited": ("1", False, False),
        "mixed-implicit": (None, False, True),
        "mixed-inherited": ("0", False, True),
        "mixed-direct": ("0", True, True),
    }
    fixtures = {}
    paths = []
    for name, (mode, direct, mixed) in variants.items():
        data = fixtures[name] = make_fixture(mode, direct, mixed)
        verify_package(data, mode, direct, SHORT_LINES if mixed else "X\nZ")
        path = directory / f"{name}.docx"
        path.write_bytes(data)
        paths.append(path)
    verify_pairs(fixtures)
    if args.writer:
        writer_words(directory, paths)
    if args.native_examples:
        native_rows(args.native_examples.resolve(), paths)


if __name__ == "__main__":
    main()
