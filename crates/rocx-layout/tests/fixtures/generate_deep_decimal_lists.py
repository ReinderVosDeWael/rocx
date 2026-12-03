"""Generate independent direct nine-level decimal lists and a deepest-start control."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_decimal_lists import add
from generate_keep_next import base_document, deterministic_docx

HERE = Path(__file__).resolve().parent
BODY = (
    *((f"Branch {i + 1}", 7, i) for i in range(9)),
    ("Second root", 8, 0), ("Second child", 8, 1), ("Unnumbered", None, None),
    ("Deep sibling", 7, 8), ("New parent", 7, 7), ("Deep restart", 7, 8),
    ("Second sibling", 8, 1),
    *((f"Restart {i + 1}", 7, i) for i in range(9)),
)


def template(level):
    return "".join(f"%{i + 1}." for i in range(level + 1))


def generate(deep_start):
    doc = base_document("Direct nine-level decimal lists (#49)")
    doc.sections[0].page_width = Twips(9100)
    doc.sections[0].page_height = Twips(1450)
    numbering = doc.part.numbering_part.element
    for child in list(numbering):
        numbering.remove(child)
    abstract = add(numbering, "abstractNum", abstractNumId=0)
    add(abstract, "multiLevelType", val="multilevel")
    for i in range(9):
        indent = 2700 + 180 * i
        level = add(abstract, "lvl", ilvl=i)
        add(level, "start", val={0: 2, 8: deep_start}.get(i, 1))
        add(level, "numFmt", val="decimal")
        add(level, "suff", val="tab")
        add(level, "lvlText", val=template(i))
        add(level, "lvlJc", val="left")
        props = add(level, "pPr")
        add(add(props, "tabs"), "tab", val="num", pos=indent)
        add(props, "ind", left=indent, hanging=2400)
    for instance in (7, 8):
        add(add(numbering, "num", numId=instance), "abstractNumId", val=0)
    for text, instance, level in BODY:
        p = doc.add_paragraph(text)
        if instance is not None:
            num = p._p.get_or_add_pPr().get_or_add_numPr()
            num.get_or_add_ilvl().val = level
            num.get_or_add_numId().val = instance
    return deterministic_docx(doc)


def verify(data, start):
    doc = Document(BytesIO(data))
    body = []
    for p in doc.paragraphs:
        num = p._p.pPr.numPr if p._p.pPr is not None else None
        body.append((p.text, num.numId.val if num is not None else None,
                     num.ilvl.val if num is not None else None))
    assert tuple(body) == BODY
    levels = doc.part.numbering_part.element.xpath("w:abstractNum/w:lvl")
    assert [int(level.get(qn("w:ilvl"))) for level in levels] == list(range(9))
    assert [level.find(qn("w:lvlText")).get(qn("w:val")) for level in levels] == [
        template(i) for i in range(9)
    ]
    assert [int(level.find(qn("w:start")).get(qn("w:val"))) for level in levels] == [
        2, 1, 1, 1, 1, 1, 1, 1, start
    ]
    assert all(level.find(qn("w:lvlRestart")) is None for level in levels)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    base, alt = generate(3), generate(7)
    for start, data, suffix in ((3, base, ""), (7, alt, "-alt")):
        verify(data, start)
        path = HERE / f"physical-deep-decimal{suffix}.docx"
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data
    with ZipFile(BytesIO(base)) as a, ZipFile(BytesIO(alt)) as b:
        assert a.namelist() == b.namelist()
        part = "word/numbering.xml"
        assert [n for n in a.namelist() if a.read(n) != b.read(n)] == [part]
        old, new = (f'<w:lvl w:ilvl="8"><w:start w:val="{n}"/>'.encode() for n in (3, 7))
        assert a.read(part).count(old) == 1 and a.read(part).replace(old, new) == b.read(part)
    print("Nine-level DOCX controls are reproducible; only the deepest start differs.")


if __name__ == "__main__":
    main()
