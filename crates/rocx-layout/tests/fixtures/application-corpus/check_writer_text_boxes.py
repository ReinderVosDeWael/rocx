"""Replay Writer's inline and floating WPS text-box witness."""

from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document

from check_writer_inline_ellipse import NS, export

HERE = Path(__file__).resolve().parent
DOCX = HERE / "writer-text-boxes.docx"


def check_package(replay):
    with ZipFile(DOCX) as retained, ZipFile(replay) as generated:
        assert sorted(retained.namelist()) == sorted(generated.namelist())
        for name in retained.namelist():
            assert retained.read(name) == generated.read(name), name
        assert b"LibreOffice/25.8.7.3$Linux_X86_64" in retained.read("docProps/app.xml")
        root = ET.fromstring(retained.read("word/document.xml"))

    assert [p.text for p in Document(DOCX).paragraphs] == ["Before.", "", "After."]
    inline, anchor = root.findall("w:body/w:p//w:drawing/*", NS)
    assert inline.tag == f"{{{NS['wp']}}}inline"
    assert anchor.tag == f"{{{NS['wp']}}}anchor"
    assert anchor.get("behindDoc") == "0" and anchor.find("wp:wrapNone", NS) is not None
    for axis, offset in (("H", "2794000"), ("V", "1117600")):
        position = anchor.find(f"wp:position{axis}", NS)
        assert position.get("relativeFrom") == "page"
        assert position.findtext("wp:posOffset", namespaces=NS) == offset

    word_val = f"{{{NS['w']}}}val"
    for box, prefix in ((inline, "Inline"), (anchor, "Float")):
        assert box.find("wp:extent", NS).attrib == {"cx": "1066165", "cy": "558165"}
        data = box.find("a:graphic/a:graphicData", NS)
        assert data.get("uri") == NS["wps"]
        shape = data.find("wps:wsp", NS)
        assert shape.find("wps:spPr/a:xfrm/a:ext", NS).attrib == {
            "cx": "1066320", "cy": "558000",
        }
        assert shape.find("wps:bodyPr/a:noAutofit", NS) is not None
        rows = shape.findall("wps:txbx/w:txbxContent/w:p/w:r", NS)
        assert [
            (row.findtext("w:t", namespaces=NS),
             row.find("w:rPr/w:sz", NS).get(word_val),
             row.find("w:rPr/w:color", NS).get(word_val))
            for row in rows
        ] == [(f"{prefix} one", "20", "2050B0"), (f"{prefix} two", "22", "C02030")]


def check_pdf(pdf):
    bbox = subprocess.check_output(["pdftotext", "-bbox", pdf, "-"])
    (page,) = ET.fromstring(bbox).findall(".//{*}page")
    assert [word.text for word in page] == [
        "Before.", "Inline", "one", "Inline", "two", "After.", "Float", "one", "Float", "two",
    ]
    for index, (x, y) in {
        0: (70.95, 70.86), 1: (70.95, 84.87), 3: (70.95, 96.49),
        5: (70.95, 128.86), 6: (220.10, 88.02), 8: (220.10, 99.64),
    }.items():
        assert abs(float(page[index].get("xMin")) - x) <= 0.1
        assert abs(float(page[index].get("yMin")) - y) <= 0.1


if __name__ == "__main__":
    with TemporaryDirectory(prefix="rocx-writer-text-boxes-") as directory:
        scratch = Path(directory)
        export(DOCX.with_suffix(".fodt"), "docx:Office Open XML Text", scratch)
        check_package(scratch / DOCX.name)
        export(DOCX, "pdf:writer_pdf_Export", scratch)
        check_pdf(scratch / DOCX.with_suffix(".pdf").name)
    print("Writer reproduced both WPS text boxes and their PDF text positions.")
