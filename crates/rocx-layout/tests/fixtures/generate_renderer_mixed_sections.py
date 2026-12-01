"""Produce the painter's independent two-sheet, mixed-size witness."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.shared import Pt
from generate_next_page_sections import PAGES, PAGE_FIELDS, generate as section_package

FIXTURE = Path(__file__).with_name("physical-renderer-mixed-sections.docx")


def generate():
    doc = Document(BytesIO(section_package()))
    doc.core_properties.title = "Physical SVG renderer mixed-size sections"
    for paragraph in (doc.paragraphs[0], doc.paragraphs[-1]):
        paragraph.clear()
        paragraph.add_run("A")
        paragraph.add_run("X").font.size = Pt(19.5)

    raw, result = BytesIO(), BytesIO()
    doc.save(raw)
    with ZipFile(raw) as source, ZipFile(result, "w") as target:
        for name in sorted(source.namelist()):
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            target.writestr(entry, source.read(name), ZIP_DEFLATED, compresslevel=9)
    return result.getvalue()


def verify(data):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["AX", "Alpha Delta", "Alpha Delta", "AX"]
    for paragraph in (doc.paragraphs[0], doc.paragraphs[-1]):
        first, second = paragraph.runs
        assert first.font.size is None
        assert second.font.size.pt == 19.5
    assert doc.styles["Normal"].font.size.pt == 12
    assert len(doc.sections) == 2
    for section, page in zip(doc.sections, PAGES, strict=True):
        assert tuple(getattr(section, name).twips for name, _, _ in PAGE_FIELDS) == page
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    expected = generate()
    if args.generate:
        FIXTURE.write_bytes(expected)
    actual = FIXTURE.read_bytes()
    verify(actual)
    assert actual == expected, "fixture differs from independent regeneration"


if __name__ == "__main__":
    main()
