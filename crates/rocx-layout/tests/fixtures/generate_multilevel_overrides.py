"""Isolate three concrete overrides through the ninth authored list level."""

import argparse
from copy import deepcopy
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn

from generate_decimal_lists import add
from generate_deep_decimal_lists import BODY, generate as generate_deep
from generate_keep_next import deterministic_docx

HERE = Path(__file__).resolve().parent
MODES = ("ordered", "reordered", "duplicate")


def generate(mode):
    doc = Document(BytesIO(generate_deep(3)))
    numbers = doc.part.numbering_part.element
    concrete, = numbers.xpath("w:num[@w:numId='7']")
    template, = numbers.xpath("w:abstractNum/w:lvl[@w:ilvl='1']")
    roman = deepcopy(template)
    roman.find(qn("w:numFmt")).set(qn("w:val"), "lowerRoman")
    roman.find(qn("w:lvlText")).set(qn("w:val"), "%2.")
    roman.find(qn("w:start")).set(qn("w:val"), "4")
    for level in ([0, 1, 8] if mode != "reordered" else [8, 1, 0]):
        override = add(concrete, "lvlOverride", ilvl=level)
        if level == 1:
            override.append(roman)
        else:
            add(override, "startOverride", val=7 if level == 0 else 0)
    if mode == "duplicate":
        add(add(concrete, "lvlOverride", ilvl=1), "startOverride", val=2)
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == [text for text, _, _ in BODY]
    numbers = doc.part.numbering_part.element
    assert not numbers.xpath("w:num[@w:numId='8']/w:lvlOverride")
    entries = numbers.xpath("w:num[@w:numId='7']/w:lvlOverride/@w:ilvl")
    assert entries == {
        "ordered": ["0", "1", "8"], "reordered": ["8", "1", "0"],
        "duplicate": ["0", "1", "8", "1"],
    }[mode]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    baseline = generate_deep(3)
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        with ZipFile(BytesIO(baseline)) as base, ZipFile(BytesIO(data)) as variant:
            assert [n for n in base.namelist() if base.read(n) != variant.read(n)] == ["word/numbering.xml"]
        path = HERE / f"physical-multilevel-overrides-{mode}.docx"
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("Multilevel override controls reproduce; only numbering.xml differs.")
