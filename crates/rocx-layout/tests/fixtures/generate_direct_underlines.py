"""Generate independently authored direct single-underline fixtures."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.shared import RGBColor

from generate_keep_next import base_document, deterministic_docx

MAIN = "word/document.xml"
FIXTURES = {
    "physical-direct-underlines.docx": True,
    "physical-direct-underlines-plain.docx": False,
}


def generate(underline):
    doc = base_document("Direct run underlines (#137)")
    paragraph = doc.add_paragraph()
    prefix = paragraph.add_run("See ")
    middle = paragraph.add_run("Alpha Delta")
    middle.font.color.rgb = RGBColor.from_string("253C99")
    if underline:
        prefix.underline = middle.underline = True
    paragraph.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify():
    data = {name: generate(flag) for name, flag in FIXTURES.items()}
    for name, flag in FIXTURES.items():
        first, second = Document(BytesIO(data[name])).paragraphs
        assert [first.text, second.text] == ["See Alpha Delta now", "After"]
        assert [run.underline for run in first.runs] == ([True, True, None] if flag else [None] * 3)
        assert str(first.runs[1].font.color.rgb) == "253C99"
    decorated_data, plain_data = data.values()
    with ZipFile(BytesIO(decorated_data)) as decorated, ZipFile(BytesIO(plain_data)) as plain:
        assert decorated.namelist() == plain.namelist()
        assert {name for name in plain.namelist() if decorated.read(name) != plain.read(name)} == {MAIN}
        assert decorated.read(MAIN).count(b'<w:u w:val="single"/>') == 2
        assert (
            decorated.read(MAIN).replace(b'<w:u w:val="single"/>', b"").replace(b"<w:rPr></w:rPr>", b"")
            == plain.read(MAIN)
        )
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for name, data in verify().items():
        fixture = Path(__file__).with_name(name)
        if args.generate:
            fixture.write_bytes(data)
        elif fixture.read_bytes() != data:
            parser.exit(1, f"{name} differs from independent regeneration\n")
    print("Fixtures OK: same document with and without two single underlines")
