"""Generate and verify the independent #169 trailing page-break fixture pair."""

import argparse
from datetime import datetime, timezone
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.enum.text import WD_BREAK
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt, Twips

HERE = Path(__file__).parent
BREAK = HERE / "physical-trailing-page-break.docx"
FLAT = HERE / "physical-trailing-page-break-flat.docx"
LEFT_TO_RIGHT = HERE / "physical-trailing-page-break-start.docx"
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
PAGE = {
    "page_width": 1600,
    "page_height": 1680,
    "left_margin": 200,
    "right_margin": 200,
    "top_margin": 200,
    "bottom_margin": 200,
    "header_distance": 100,
    "footer_distance": 100,
    "gutter": 0,
}
BREAK_XML = b'<w:r><w:br w:type="page"/></w:r>'
START_XML = b'<w:pPr><w:bidi w:val="0"/><w:jc w:val="start"/></w:pPr>'


def generate(with_break, with_start=False):
    doc = Document()
    doc.core_properties.title = "Physical trailing page-break fixture (#169)"
    stamp = datetime(2000, 1, 1, tzinfo=timezone.utc)
    doc.core_properties.created = doc.core_properties.modified = stamp
    # The python-docx template omits the schema-required zoom percentage.
    doc.settings.element.find(qn("w:zoom")).set(qn("w:percent"), "100")
    for name, value in PAGE.items():
        setattr(doc.sections[0], name, Twips(value))
    defaults = doc.styles.element.find(qn("w:docDefaults"))
    defaults.getparent().remove(defaults)
    doc.styles["Normal"].font.size = Pt(12)
    before = doc.add_paragraph("Before")
    if with_break:
        before.add_run().add_break(WD_BREAK.PAGE)
    after = doc.add_paragraph("After")
    if with_start:
        for paragraph in (before, after):
            props = paragraph._p.get_or_add_pPr()
            for name, value in (("bidi", "0"), ("jc", "start")):
                prop = OxmlElement(f"w:{name}")
                prop.set(qn("w:val"), value)
                props.append(prop)

    raw, result = BytesIO(), BytesIO()
    doc.save(raw)
    with ZipFile(raw) as source, ZipFile(result, "w") as target:
        for name in sorted(source.namelist()):
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            target.writestr(entry, source.read(name), ZIP_DEFLATED, compresslevel=9)
    return result.getvalue()


def verify(data, with_break):
    doc = Document(BytesIO(data))
    assert len(doc.sections) == 1
    for name, value in PAGE.items():
        assert getattr(doc.sections[0], name).twips == value, name
    assert [p.text for p in doc.paragraphs] == ["Before", "After"]
    assert doc.styles["Normal"].font.size.pt == 12
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        document = ET.fromstring(package.read("word/document.xml"))
        styles = ET.fromstring(package.read("word/styles.xml"))
    assert styles.find(f"{W}docDefaults") is None
    normal = styles.find(f"{W}style[@{W}styleId='Normal']")
    assert normal.get(f"{W}default") == "1"
    assert normal.find(f"{W}pPr") is None
    assert normal.find(f"{W}basedOn") is None
    assert [(p.tag, p.attrib) for p in normal.find(f"{W}rPr")] == [
        (f"{W}sz", {f"{W}val": "24"})
    ]
    body = document.find(f"{W}body")
    assert [p.tag for p in body] == [f"{W}p", f"{W}p", f"{W}sectPr"]
    for paragraph, text in zip(body[:2], ("Before", "After")):
        assert paragraph[0].tag == f"{W}r"
        assert len(paragraph[0]) == 1 and paragraph[0][0].tag == f"{W}t"
        assert paragraph[0][0].text == text
    assert len(body[0]) == (2 if with_break else 1)
    assert len(body[1]) == 1
    if with_break:
        run = body[0][1]
        assert run.tag == f"{W}r" and not run.attrib and len(run) == 1
        assert run[0].tag == f"{W}br" and run[0].attrib == {f"{W}type": "page"}
        assert len(run[0]) == 0 and run[0].text is None


def verify_pair(broken, flat):
    with ZipFile(BytesIO(broken)) as first, ZipFile(BytesIO(flat)) as second:
        assert first.namelist() == second.namelist()
        for name in first.namelist():
            left, right = first.read(name), second.read(name)
            if name == "word/document.xml":
                assert left.count(BREAK_XML) == 1
                left = left.replace(BREAK_XML, b"", 1)
            assert left == right, name


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true", help="write both fixtures")
    args = parser.parse_args()
    generated = (generate(True), generate(False))
    data = generated if args.generate else (BREAK.read_bytes(), FLAT.read_bytes())
    for actual, expected, with_break in zip(data, generated, (True, False)):
        verify(actual, with_break)
        assert actual == expected, "fixture differs from deterministic regeneration"
    verify_pair(*data)
    if args.generate:
        BREAK.write_bytes(data[0])
        FLAT.write_bytes(data[1])
    start = generate(True, with_start=True)
    if args.generate:
        LEFT_TO_RIGHT.write_bytes(start)
    assert LEFT_TO_RIGHT.read_bytes() == start
    assert [p.text for p in Document(BytesIO(start)).paragraphs] == ["Before", "After"]
    with ZipFile(BytesIO(start)) as logical, ZipFile(BytesIO(data[0])) as left:
        assert logical.namelist() == left.namelist()
        for name in left.namelist():
            actual = logical.read(name)
            if name == "word/document.xml":
                assert actual.count(START_XML) == 2
                actual = actual.replace(START_XML, b"")
            assert actual == left.read(name), name
    print("Fixtures OK: independent readback, raw break run, start alignment, package equality, deterministic ZIP")


if __name__ == "__main__":
    main()
