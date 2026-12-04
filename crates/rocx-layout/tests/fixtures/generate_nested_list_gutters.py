"""Generate mixed nested default gutters with a local concrete replacement."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Pt

from generate_decimal_lists import add
from generate_deep_decimal_lists import BODY, generate as generate_deep
from generate_keep_next import deterministic_docx

HERE = Path(__file__).resolve().parent


def generate(replace):
    doc = Document(BytesIO(generate_deep(3)))
    doc.sections[0].left_margin = Pt(36)
    numbering = doc.part.numbering_part.element
    levels = numbering.xpath("w:abstractNum/w:lvl")
    for i, alignment, suffix in ((1, "center", "tab"), (2, "right", "tab"), (3, "end", "space")):
        level = levels[i]
        level.remove(level.find(qn("w:pPr")))
        level.find(qn("w:lvlJc")).set(qn("w:val"), alignment)
        level.find(qn("w:suff")).set(qn("w:val"), suffix)
        level.find(qn("w:lvlText")).set(qn("w:val"), f"%{i + 1}.")
    if replace:
        instance, = numbering.xpath("w:num[@w:numId='7']")
        level = add(add(instance, "lvlOverride", ilvl=1), "lvl", ilvl=1)
        for field, value in (("start", 4), ("numFmt", "upperRoman"), ("lvlRestart", 1),
                             ("isLgl", 1), ("suff", "nothing"), ("lvlText", "(%2)"), ("lvlJc", "start")):
            add(level, field, val=value)
    data = deterministic_docx(doc)
    reopened = Document(BytesIO(data))
    assert [p.text for p in reopened.paragraphs] == [text for text, _, _ in BODY]
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    base, replacement = generate(False), generate(True)
    with ZipFile(BytesIO(base)) as before, ZipFile(BytesIO(replacement)) as after:
        assert before.namelist() == after.namelist()
        assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/numbering.xml"]
    for mode, data in (("base", base), ("replacement", replacement)):
        path = HERE / f"physical-nested-list-gutters-{mode}.docx"
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("Nested default-gutter controls reproduce.")
