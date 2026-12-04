"""Isolate implicit list depth and a numbering-level heading association."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn

from generate_decimal_lists import add
from generate_deep_decimal_lists import BODY, generate as generate_deep
from generate_keep_next import deterministic_docx

HERE = Path(__file__).resolve().parent
MODES = ("implicit", "associated", "missing")


def generate(mode):
    doc = Document(BytesIO(generate_deep(3)))
    catalog = doc.part.numbering_part.element
    abstract, = catalog.xpath("w:abstractNum")
    abstract.remove(abstract.find(qn("w:multiLevelType")))
    top = abstract.find(qn("w:lvl"))
    if mode != "implicit":
        style = add(top, "pStyle", val="Heading1" if mode == "associated" else "MissingHeading")
        top.insert(2, style)
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == [text for text, _, _ in BODY]
    assert all(p.style.name == "Normal" for p in doc.paragraphs)
    catalog = doc.part.numbering_part.element
    assert not catalog.xpath("w:abstractNum/w:multiLevelType")
    assert catalog.xpath("w:abstractNum/w:lvl/w:pStyle/@w:val") == {
        "implicit": [], "associated": ["Heading1"], "missing": ["MissingHeading"],
    }[mode]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    baseline = generate_deep(3)
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        with ZipFile(BytesIO(baseline)) as a, ZipFile(BytesIO(data)) as b:
            assert a.namelist() == b.namelist()
            assert [n for n in a.namelist() if a.read(n) != b.read(n)] == ["word/numbering.xml"]
        path = HERE / f"physical-numbering-heading-{mode}.docx"
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("Implicit depth and heading association controls reproduce.")
