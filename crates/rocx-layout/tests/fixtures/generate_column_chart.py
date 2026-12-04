"""Create independent workbook-free column chart layout controls."""

import argparse
from io import BytesIO
from pathlib import Path
from posixpath import join, normpath
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import CONTENT_TYPE as CT, RELATIONSHIP_TYPE as RT
from docx.opc.packuri import PackURI
from docx.opc.part import Part
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls
from docx.shared import Twips

from generate_direct_hyperlinks import REL
from generate_keep_next import W, base_document, deterministic_docx

CHART = "http://schemas.openxmlformats.org/drawingml/2006/chart"
C = f"{{{CHART}}}"
R = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
WP = "{http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing}"
PART = "word/data/quarterly.xml"
LABELS = ("East", "West", "North")
MODES = ("positive", "negative", "wider", "fractional", "zero", "precision", "tiny", "axis-mismatch")


def values(mode):
    west = {"negative": "-3", "fractional": "3.25", "zero": "0", "precision": "3.125"}.get(mode, "3")
    return ("4", west, "8")


def chart_xml(mode):
    def points(items):
        return "".join(f'<c:pt idx="{i}"><c:v>{item}</c:v></c:pt>' for i, item in enumerate(items))

    return f"""<c:chartSpace xmlns:c="{CHART}">
<c:chart><c:plotArea><c:barChart>
<c:barDir val="col"/><c:grouping val="clustered"/>
<c:ser><c:idx val="0"/><c:order val="0"/>
<c:cat><c:strLit><c:ptCount val="3"/>{points(LABELS)}</c:strLit></c:cat>
<c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="3"/>{points(values(mode))}</c:numLit></c:val>
</c:ser><c:axId val="17"/><c:axId val="29"/></c:barChart>
<c:catAx><c:axId val="17"/><c:scaling><c:orientation val="minMax"/></c:scaling>
<c:axPos val="b"/><c:crossAx val="29"/><c:crosses val="autoZero"/></c:catAx>
<c:valAx><c:axId val="29"/><c:scaling><c:orientation val="minMax"/></c:scaling>
<c:axPos val="l"/><c:crossAx val="{'18' if mode == 'axis-mismatch' else '17'}"/><c:crosses val="autoZero"/>
<c:crossBetween val="between"/></c:valAx>
</c:plotArea></c:chart></c:chartSpace>""".encode("utf-8")


def extent(mode):
    width = {"wider": 240, "tiny": 12}.get(mode, 180)
    return width * 12700, 96 * 12700


def generate(mode):
    doc = base_document("Standalone literal-data column chart controls (#56)")
    doc.sections[0].page_width = Twips(5600)
    doc.sections[0].page_height = Twips(3600)
    doc.add_paragraph("Before")
    p = doc.add_paragraph()
    part = Part(PackURI(f"/{PART}"), CT.DML_CHART, chart_xml(mode), doc.part.package)
    relationship = doc.part.relate_to(part, RT.CHART)
    width, height = extent(mode)
    p.add_run()._r.append(parse_xml(f"""<w:drawing {nsdecls('w', 'wp', 'a', 'r')} xmlns:c="{CHART}">
<wp:inline><wp:extent cx="{width}" cy="{height}"/><wp:docPr id="1" name="Quarterly data"/>
<a:graphic><a:graphicData uri="{CHART}"><c:chart r:id="{relationship}"/></a:graphicData></a:graphic>
</wp:inline></w:drawing>"""))
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "", "After"]
    (shape,) = doc.inline_shapes
    assert (shape.width, shape.height) == extent(mode)
    with ZipFile(BytesIO(data)) as package:
        main = ET.fromstring(package.read("word/document.xml"))
        (chart,) = tuple(main.iter(f"{C}chart"))
        assert main.find(f".//{W}drawing/{WP}inline") is not None
        rid = chart.get(f"{R}id")
        relationships = ET.fromstring(package.read("word/_rels/document.xml.rels"))
        (rel,) = relationships.findall(f"{REL}Relationship[@Id='{rid}']")
        assert rel.get("Type") == RT.CHART and rel.get("TargetMode") in (None, "Internal")
        assert normpath(join("word", rel.get("Target"))) == PART
        assert not any("embeddings/" in path or path.endswith("quarterly.xml.rels") for path in package.namelist())
        root = ET.fromstring(package.read(PART))
        assert root.find(f".//{C}barDir").get("val") == "col"
        for kind, expected in (("strLit", LABELS), ("numLit", values(mode))):
            series = root.find(f".//{C}{kind}")
            assert series.find(f"{C}ptCount").get("val") == str(len(expected))
            assert [(int(p.get("idx")), p.find(f"{C}v").text) for p in series.findall(f"{C}pt")] == list(enumerate(expected))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-column-chart-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Standalone column charts reproduce with independent package and data readback.")
