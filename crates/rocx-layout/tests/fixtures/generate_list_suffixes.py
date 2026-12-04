"""Isolate tab, space and no separator on an otherwise unformatted list."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn

from generate_decimal_lists import BODY, generate as generate_decimal
from generate_keep_next import deterministic_docx

HERE = Path(__file__).resolve().parent
MODES = ("tab", "space", "nothing")


def generate(mode):
    doc = Document(BytesIO(generate_decimal(start=11)))
    catalog = doc.part.numbering_part.element
    level, = catalog.xpath("w:abstractNum/w:lvl")
    level.remove(level.find(qn("w:pPr")))
    level.remove(level.find(qn("w:lvlJc")))
    level.find(qn("w:suff")).set(qn("w:val"), mode)
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    assert [paragraph.text for paragraph in doc.paragraphs] == [text for text, _ in BODY]
    level, = doc.part.numbering_part.element.xpath("w:abstractNum/w:lvl")
    assert level.find(qn("w:suff")).get(qn("w:val")) == mode
    assert level.find(qn("w:pPr")) is None


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    baseline = generate("tab")
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        with ZipFile(BytesIO(baseline)) as a, ZipFile(BytesIO(data)) as b:
            assert a.namelist() == b.namelist()
            for name in a.namelist():
                expected = a.read(name)
                if name == "word/numbering.xml":
                    expected = expected.replace(b'<w:suff w:val="tab"/>', f'<w:suff w:val="{mode}"/>'.encode())
                assert b.read(name) == expected
        path = HERE / f"physical-list-suffix-{mode}.docx"
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("List separator controls reproduce; only w:suff changes.")
