"""Create reciprocal style-link, direct, concrete-override and broken list controls."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn

from generate_decimal_lists import add
from generate_deep_decimal_lists import BODY, generate as generate_deep
from generate_keep_next import deterministic_docx

MODES = ("direct", "alias", "override", "missing", "loop")
HERE = Path(__file__).resolve().parent
STYLE = "IndependentNumbering"


def generate(mode):
    doc = Document(BytesIO(generate_deep(3)))
    if mode != "direct":
        numbering = doc.part.numbering_part.element
        terminal = numbering.find(qn("w:abstractNum"))
        link = add(terminal, "styleLink", val=STYLE)
        terminal.insert(1, link)
        abstract = add(numbering, "abstractNum", abstractNumId=1)
        numbering.insert(1, abstract)
        add(abstract, "multiLevelType", val="multilevel")
        add(abstract, "numStyleLink", val=STYLE if mode != "missing" else "MissingNumbering")
        for instance in numbering.xpath("w:num"):
            instance.find(qn("w:abstractNumId")).set(qn("w:val"), "1")
        add(add(numbering, "num", numId=42), "abstractNumId", val=1 if mode == "loop" else 0)
        if mode == "override":
            first = numbering.xpath("w:num[@w:numId='7']")[0]
            add(add(first, "lvlOverride", ilvl=8), "startOverride", val=7)
        style = add(doc.styles.element, "style", type="numbering", styleId=STYLE)
        add(style, "name", val="Independent numbering")
        add(add(add(style, "pPr"), "numPr"), "numId", val=42)
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    observed = []
    for p in doc.paragraphs:
        num = p._p.pPr.numPr if p._p.pPr is not None else None
        observed.append((p.text, num.numId.val if num is not None else None,
                         num.ilvl.val if num is not None else None))
    assert tuple(observed) == BODY
    if mode == "direct":
        return
    part = doc.part.numbering_part.element
    assert len(part.xpath("w:abstractNum[@w:abstractNumId='0']/w:lvl")) == 9
    owner, = part.xpath("w:abstractNum[@w:abstractNumId='0']/w:styleLink")
    assert owner.get(qn("w:val")) == STYLE
    alias, = part.xpath("w:abstractNum[@w:abstractNumId='1']/w:numStyleLink")
    assert alias.get(qn("w:val")) == ("MissingNumbering" if mode == "missing" else STYLE)
    assert not part.xpath("w:abstractNum[@w:abstractNumId='1']/w:lvl")
    concrete, = part.xpath("w:num[@w:numId='42']/w:abstractNumId")
    assert concrete.get(qn("w:val")) == ("1" if mode == "loop" else "0")
    style, = doc.styles.element.xpath(f"w:style[@w:styleId='{STYLE}']")
    assert style.get(qn("w:type")) == "numbering"
    owner_ref, = style.xpath("w:pPr/w:numPr/w:numId")
    assert owner_ref.get(qn("w:val")) == "42"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    direct = generate("direct")
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        with ZipFile(BytesIO(direct)) as base, ZipFile(BytesIO(data)) as variant:
            assert base.namelist() == variant.namelist()
            changed = {name for name in base.namelist() if base.read(name) != variant.read(name)}
            assert changed == (set() if mode == "direct" else {"word/numbering.xml", "word/styles.xml"})
        fixture = HERE / f"physical-numbering-alias-{mode}.docx"
        if args.generate:
            fixture.write_bytes(data)
        elif fixture.read_bytes() != data:
            parser.exit(1, f"{fixture.name} differs from independent regeneration\n")
    print("Numbering alias controls reproduce; only the styles and numbering parts differ.")
