"""Generate and verify the independent direct keep-with-next fixture."""

import argparse
from datetime import datetime, timezone
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Pt, Twips

FIXTURE = Path(__file__).with_name("physical-keep-next.docx")
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
PARAGRAPHS = (("First", None), ("Second", None), ("Lead", True), ("Tail", False))


def base_document(title):
    doc = Document()
    doc.core_properties.title = title
    stamp = datetime(2000, 1, 1, tzinfo=timezone.utc)
    doc.core_properties.created = doc.core_properties.modified = stamp
    section = doc.sections[0]
    section.page_width = Twips(1600)
    section.page_height = Twips(1250)
    section.left_margin = section.right_margin = Twips(200)
    section.top_margin = section.bottom_margin = Twips(200)
    section.gutter = Twips(0)
    defaults = doc.styles.element.find(qn("w:docDefaults"))
    defaults.getparent().remove(defaults)
    doc.styles["Normal"].font.size = Pt(12)
    # python-docx's stock settings omit the schema-required zoom percentage.
    doc.settings.element.find(qn("w:zoom")).set(qn("w:percent"), "100")
    return doc


def deterministic_docx(doc):
    raw = BytesIO()
    doc.save(raw)
    result = BytesIO()
    with ZipFile(raw) as source, ZipFile(result, "w") as target:
        for name in sorted(source.namelist()):
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            target.writestr(entry, source.read(name), ZIP_DEFLATED, compresslevel=9)
    return result.getvalue()


def generate():
    doc = base_document("Physical keep-with-next fixture (#111)")
    for text, keep in PARAGRAPHS:
        p = doc.add_paragraph(text)
        if keep is not None:
            p.paragraph_format.keep_with_next = keep
    return deterministic_docx(doc)


def verify(data):
    doc = Document(BytesIO(data))
    assert len(doc.sections) == 1
    assert doc.sections[0].page_height.twips == 1250
    assert doc.styles["Normal"].font.size.pt == 12
    assert tuple((p.text, p.paragraph_format.keep_with_next) for p in doc.paragraphs) == PARAGRAPHS
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
    assert [child.tag for child in body] == [f"{W}p"] * 4 + [f"{W}sectPr"]
    for paragraph, (text, keep) in zip(body[:-1], PARAGRAPHS):
        assert paragraph.find(f"{W}r/{W}t").text == text
        props = paragraph.find(f"{W}pPr")
        if keep is None:
            assert props is None
        else:
            assert [p.tag for p in props] == [f"{W}keepNext"]
            assert props[0].attrib == ({} if keep else {f"{W}val": "0"})
    assert body[-1].find(f"{W}pgSz").get(f"{W}h") == "1250"
    assert body[-1].find(f"{W}pgMar").get(f"{W}top") == "200"
    assert body[-1].find(f"{W}pgMar").get(f"{W}bottom") == "200"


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
    print("Fixture OK: true and false direct keepNext, plain runs, reproducible ZIP")
