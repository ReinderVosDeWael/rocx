"""Generate and check upper/lower Roman revisions of the same list geometry."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn

from generate_decimal_lists import BODY, generate

FORMAT = {
    "physical-roman-lists.docx": "upperRoman",
    "physical-roman-lists-lower.docx": "lowerRoman",
}


def verify():
    fixtures = {name: generate(fmt, 4) for name, fmt in FORMAT.items()}
    for name, fmt in FORMAT.items():
        doc = Document(BytesIO(fixtures[name]))
        assert [(p.text, str(p._p.pPr.numPr.numId.val) if p._p.pPr is not None else None)
                for p in doc.paragraphs] == [(text, str(id_) if id_ else None) for text, id_ in BODY]
        level, = doc.part.numbering_part.element.xpath("./w:abstractNum/w:lvl")
        assert level.find(qn("w:start")).get(qn("w:val")) == "4"
        assert level.find(qn("w:numFmt")).get(qn("w:val")) == fmt
    upper, lower = fixtures.values()
    with ZipFile(BytesIO(upper)) as first, ZipFile(BytesIO(lower)) as second:
        assert first.namelist() == second.namelist()
        assert {n for n in first.namelist() if first.read(n) != second.read(n)} == {"word/numbering.xml"}
    return fixtures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for name, data in verify().items():
        path = Path(__file__).with_name(name)
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{name} differs from independent regeneration\n")
    print("Fixtures OK: only the Roman number format differs")
