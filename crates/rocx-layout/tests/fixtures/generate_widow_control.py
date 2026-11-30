"""Generate and verify the independent direct widow/orphan control fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document

from generate_keep_next import W, base_document, deterministic_docx

FIXTURE = Path(__file__).with_name("physical-widow-control.docx")
TEXT = "Alpha Delta Alpha Delta"


def generate():
    doc = base_document("Direct widow/orphan control fixture (#113)")
    doc.add_paragraph(TEXT).paragraph_format.widow_control = True
    return deterministic_docx(doc)


def verify(data):
    doc = Document(BytesIO(data))
    assert [(p.text, p.paragraph_format.widow_control) for p in doc.paragraphs] == [(TEXT, True)]
    assert len(doc.paragraphs[0].runs) == 1
    assert doc.sections[0].page_height.twips == 1250
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
    assert [child.tag for child in body] == [f"{W}p", f"{W}sectPr"]
    assert [p.tag for p in body[0][0]] == [f"{W}widowControl"]
    assert body[0][0][0].attrib == {}
    assert body[0].find(f"{W}r/{W}t").text == TEXT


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
    print("Fixture OK: explicit widowControl, plain text, reproducible ZIP")
