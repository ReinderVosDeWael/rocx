"""Exercise bounded current-level punctuation and reject an ancestor placeholder."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn

from generate_decimal_lists import add
from generate_deep_decimal_lists import generate as generate_deep
from generate_keep_next import deterministic_docx

HERE = Path(__file__).resolve().parent


def generate(base, nested):
    doc = Document(BytesIO(base))
    root, child, *_ = doc.part.numbering_part.element.xpath("w:abstractNum/w:lvl")
    root.find(qn("w:lvlText")).set(qn("w:val"), "%1)")
    root.find(qn("w:numFmt")).set(qn("w:val"), "lowerLetter")
    child.find(qn("w:start")).set(qn("w:val"), "4")
    child.find(qn("w:numFmt")).set(qn("w:val"), "upperRoman")
    child.insert(2, add(child, "isLgl"))
    child.find(qn("w:lvlText")).set(qn("w:val"), nested)
    data = deterministic_docx(doc)
    with ZipFile(BytesIO(base)) as before, ZipFile(BytesIO(data)) as after:
        assert before.namelist() == after.namelist()
        assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/numbering.xml"]
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    base = generate_deep(3)
    for name, template in (("current", "(%2)"), ("ancestor", "(%1)")):
        path = HERE / f"physical-numbering-punctuation-{name}.docx"
        data = generate(base, template)
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("Numbering punctuation controls reproduce.")
