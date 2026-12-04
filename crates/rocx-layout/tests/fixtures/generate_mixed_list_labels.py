"""Generate mixed Roman/decimal list labels and explicit legal-numbering controls."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn

from generate_decimal_lists import add
from generate_keep_next import deterministic_docx
from generate_numbering_alias import BODY, generate as generate_alias

MODES = ("mixed", "legal", "explicit-false", "forward-reference")
HERE = Path(__file__).resolve().parent


def generate(mode):
    doc = Document(BytesIO(generate_alias("alias")))
    part = doc.part.numbering_part.element
    roman, = part.xpath("w:abstractNum/w:lvl[@w:ilvl='1']")
    roman.find(qn("w:numFmt")).set(qn("w:val"), "lowerRoman")
    roman.find(qn("w:start")).set(qn("w:val"), "4")
    roman.find(qn("w:lvlText")).set(qn("w:val"), "%2.")
    decimal, = part.xpath("w:abstractNum/w:lvl[@w:ilvl='2']")
    if mode in ("legal", "explicit-false"):
        toggle = add(decimal, "isLgl", **({"val": "0"} if mode == "explicit-false" else {}))
        decimal.insert(2, toggle)
    if mode == "forward-reference":
        decimal.find(qn("w:lvlText")).set(qn("w:val"), "%1.%4.%3.")
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == [text for text, _, _ in BODY]
    nodes = doc.part.numbering_part.element
    assert nodes.xpath("w:abstractNum/w:lvl[@w:ilvl='1']/w:numFmt/@w:val") == ["lowerRoman"]
    assert nodes.xpath("w:abstractNum/w:lvl[@w:ilvl='1']/w:lvlText/@w:val") == ["%2."]
    toggle = nodes.xpath("w:abstractNum/w:lvl[@w:ilvl='2']/w:isLgl")
    assert [node.get(qn("w:val")) for node in toggle] == {
        "legal": [None], "explicit-false": ["0"],
    }.get(mode, [])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    baseline = generate("mixed")
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        with ZipFile(BytesIO(baseline)) as base, ZipFile(BytesIO(data)) as variant:
            assert base.namelist() == variant.namelist()
            assert [n for n in base.namelist() if base.read(n) != variant.read(n)] == (
                [] if mode == "mixed" else ["word/numbering.xml"]
            )
        path = HERE / f"physical-mixed-list-labels-{mode}.docx"
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("Mixed list controls reproduce with exact untouched parts.")
