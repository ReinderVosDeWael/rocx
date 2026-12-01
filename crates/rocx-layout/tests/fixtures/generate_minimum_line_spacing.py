"""Generate a direct minimum paragraph line-spacing fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.text import WD_LINE_SPACING
from docx.shared import Pt

from generate_keep_next import W, base_document, deterministic_docx

FIXTURE = Path(__file__).with_name("physical-minimum-line-spacing.docx")


def generate():
    doc = base_document("Minimum paragraph line spacing fixture (#135)")
    doc.add_paragraph("Before")
    spaced = doc.add_paragraph("Alpha\nBeta")
    spaced.paragraph_format.line_spacing = Pt(20)
    spaced.paragraph_format.line_spacing_rule = WD_LINE_SPACING.AT_LEAST
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "Alpha\nBeta", "After"]
    spaced = doc.paragraphs[1]
    assert spaced.paragraph_format.line_spacing_rule == WD_LINE_SPACING.AT_LEAST
    assert spaced.paragraph_format.line_spacing.pt == 20
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
    props, run = body[1]
    assert [child.tag for child in props] == [f"{W}spacing"]
    assert props[0].attrib == {f"{W}line": "400", f"{W}lineRule": "atLeast"}
    assert [child.tag for child in run] == [f"{W}t", f"{W}br", f"{W}t"]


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
    print("Fixture OK: explicit atLeast 20 pt, ordinary hard break, reproducible ZIP")
