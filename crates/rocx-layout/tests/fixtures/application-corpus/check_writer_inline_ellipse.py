"""Verify Writer DOCX provenance, exported geometry, and visible ink."""

import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document


HERE = Path(__file__).resolve().parent
FODT = HERE / "writer-inline-ellipse.fodt"
DOCX = HERE / "writer-inline-ellipse.docx"
NS = {
    "a": "http://schemas.openxmlformats.org/drawingml/2006/main",
    "mc": "http://schemas.openxmlformats.org/markup-compatibility/2006",
    "v": "urn:schemas-microsoft-com:vml",
    "w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    "wp": "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
    "wps": "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
}


def export(source, extension, scratch):
    profile = (scratch / f"profile-{source.suffix[1:]}").as_uri()
    subprocess.run(
        [
            "libreoffice", f"-env:UserInstallation={profile}", "--headless",
            "--convert-to", extension, "--outdir", scratch, source,
        ],
        check=True,
        env={**os.environ, "LC_ALL": "C.UTF-8", "TZ": "UTC"},
    )


def check_package(replay):
    with ZipFile(DOCX) as original, ZipFile(replay) as regenerated:
        assert sorted(original.namelist()) == sorted(regenerated.namelist())
        for name in original.namelist():
            assert original.read(name) == regenerated.read(name), name
        assert not any(name.startswith("word/media/") for name in original.namelist())
        assert b"LibreOffice/25.8.7.3$Linux_X86_64" in original.read("docProps/app.xml")
        root = ET.fromstring(original.read("word/document.xml"))

    doc = Document(DOCX)
    assert len(doc.sections) == 1
    assert [p.text for p in doc.paragraphs] == ["Shape before.", "", "Shape after."]
    paragraphs = root.findall("w:body/w:p", NS)
    (alt,) = paragraphs[1].findall("w:r/mc:AlternateContent", NS)
    (choice, fallback) = alt
    assert choice.get("Requires") == "wps"
    (inline,) = choice.findall("w:drawing/wp:inline", NS)
    assert inline.find("wp:extent", NS).attrib == {"cx": "508000", "cy": "304800"}
    assert not root.findall(".//wp:anchor", NS)
    data = inline.find("a:graphic/a:graphicData", NS)
    assert data.get("uri") == NS["wps"]
    shape = data.find("wps:wsp/wps:spPr", NS)
    assert shape.find("a:xfrm/a:off", NS).attrib == {"x": "0", "y": "0"}
    assert shape.find("a:xfrm/a:ext", NS).attrib == {"cx": "507960", "cy": "304920"}
    preset = shape.find("a:prstGeom", NS)
    assert preset.get("prst") == "ellipse" and len(preset.find("a:avLst", NS)) == 0
    assert shape.find("a:solidFill/a:srgbClr", NS).get("val") == "209050"
    assert shape.find("a:ln/a:noFill", NS) is not None
    assert not data.findall(".//w:txbxContent", NS)
    oval = fallback.find("w:pict/v:oval", NS)
    assert (oval.get("fillcolor"), oval.get("stroked")) == ("#209050", "f")


def check_ink(pdf, scratch):
    # 288 dpi gives four pixels per point. Use the Writer PDF from the
    # retained DOCX, not from the FODT or an SVG recreated from its XML.
    bbox = subprocess.check_output(["pdftotext", "-bbox", pdf, "-"])
    (page,) = ET.fromstring(bbox).findall(".//{*}page")
    words = page.findall("{*}word")
    assert [word.text for word in words] == ["Shape", "before.", "Shape", "after."]
    subprocess.run(
        [
            "pdftoppm", "-singlefile", "-r", "288", "-aa", "yes",
            "-aaVector", "yes", pdf, scratch / "page",
        ],
        check=True,
    )
    with (scratch / "page.ppm").open("rb") as raster:
        assert raster.readline() == b"P6\n"
        width, height = map(int, raster.readline().split())
        assert raster.readline() == b"255\n"
        rgb = raster.read()
    assert len(rgb) == width * height * 3
    fill = bytes.fromhex("209050")
    # Search exact fill samples on pixel boundaries (not matching across channels).
    indices = []
    offset = rgb.find(fill)
    while offset != -1:
        if offset % 3 == 0:
            indices.append(offset // 3)
        offset = rgb.find(fill, offset + 1)
    assert indices, "ellipse has no green ink"
    xs, ys = zip(*[(i % width, i // width) for i in indices])
    left, top, right, bottom = min(xs), min(ys), max(xs) + 1, max(ys) + 1
    assert abs((right - left) - 40 * 4) <= 2
    assert abs((bottom - top) - 24 * 4) <= 2
    assert abs(left - float(words[0].get("xMin")) * 4) <= 2
    assert float(words[1].get("yMax")) < top / 4 < bottom / 4
    assert bottom / 4 <= float(words[2].get("yMin"))
    # Ellipse ink covers ~pi/4 of the bounding box, unlike a rectangular fill.
    assert 0.75 < len(indices) / ((right - left) * (bottom - top)) < 0.81
    corner = 3 * (top * width + left)
    assert rgb[corner:corner + 3] == b"\xff\xff\xff"
    print(f"Writer ellipse has {len(indices)} fill pixels, bounds {(left, top, right, bottom)}")


if __name__ == "__main__":
    with TemporaryDirectory(prefix=".writer-ellipse-", dir=Path.cwd()) as scratch:
        scratch = Path(scratch)
        export(FODT, "docx:Office Open XML Text", scratch)
        check_package(scratch / DOCX.name)
        export(DOCX, "pdf:writer_pdf_Export", scratch)
        check_ink(scratch / DOCX.with_suffix(".pdf").name, scratch)
