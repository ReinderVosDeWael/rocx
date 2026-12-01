"""Generate and verify a later odd-page section requiring one blank sheet."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.section import WD_SECTION_START

from generate_keep_next import deterministic_docx
from generate_variant_page_stories import BODY, FIRST_HEIGHT, W, generate as variant_stories

FIXTURE = Path(__file__).with_name("physical-odd-page-section.docx")


def generate():
    doc = Document(BytesIO(variant_stories()))
    doc.core_properties.title = "Odd-page section fixture (#129)"
    doc.sections[1].start_type = WD_SECTION_START.ODD_PAGE
    return deterministic_docx(doc)


def verify(data):
    doc = Document(BytesIO(data))
    first, second = doc.sections
    assert [p.text for p in doc.paragraphs] == [text for section in BODY for text in section]
    assert first.start_type == WD_SECTION_START.NEW_PAGE
    assert second.start_type == WD_SECTION_START.ODD_PAGE
    assert first.page_height.twips == FIRST_HEIGHT
    assert first.page_width.twips != second.page_width.twips
    assert second.different_first_page_header_footer
    assert second.first_page_header.paragraphs[0].text == "First"
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
    assert body[-1].tag == f"{W}sectPr"
    assert body[-1].find(f"{W}type").get(f"{W}val") == "oddPage"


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
    print("Fixture OK: explicit later oddPage, inherited title header, reproducible ZIP")
