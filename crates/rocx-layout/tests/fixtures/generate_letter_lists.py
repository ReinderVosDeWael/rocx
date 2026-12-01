"""Generate two direct Latin letter list fixtures whose only difference is case."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn

from generate_decimal_lists import BODY, generate


def fixtures():
    for suffix, fmt in (("", "upperLetter"), ("-lower", "lowerLetter")):
        data = generate(fmt, 26, title="Physical alphabetic lists fixture (Forgejo #49)")
        doc = Document(BytesIO(data))
        assert [
            (p.text, p._p.pPr.numPr.numId.val if p._p.pPr is not None else None)
            for p in doc.paragraphs
        ] == list(BODY)
        level, = doc.part.numbering_part.element.xpath("./w:abstractNum/w:lvl")
        assert level.find(qn("w:start")).get(qn("w:val")) == "26"
        assert level.find(qn("w:numFmt")).get(qn("w:val")) == fmt
        yield Path(__file__).with_name(f"physical-letter-lists{suffix}.docx"), data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    revisions = list(fixtures())
    with ZipFile(BytesIO(revisions[0][1])) as upper, ZipFile(BytesIO(revisions[1][1])) as lower:
        assert upper.namelist() == lower.namelist()
        assert {
            name for name in upper.namelist() if upper.read(name) != lower.read(name)
        } == {"word/numbering.xml"}
        assert upper.read("word/numbering.xml").replace(
            b'w:val="upperLetter"', b'w:val="lowerLetter"'
        ) == lower.read("word/numbering.xml")
    for path, data in revisions:
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Fixtures OK: only the alphabetic number format differs")
