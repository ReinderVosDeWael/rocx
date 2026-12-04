"""Generate single-level Roman replacement and start controls for one concrete list."""

import argparse
from copy import deepcopy
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_decimal_lists import BODY, add, generate as generate_decimal
from generate_keep_next import deterministic_docx

HERE = Path(__file__).resolve().parent
MODES = ("plain", "replacement", "start", "mismatched-level")


def generate(mode):
    doc = Document(BytesIO(generate_decimal()))
    doc.sections[0].page_height = Twips(1900)
    catalog = doc.part.numbering_part.element
    level, = catalog.xpath("w:abstractNum/w:lvl")
    # Widen the common hanging gutter without changing the body origin.
    level.find(f"{qn('w:pPr')}/{qn('w:ind')}").set(qn("w:hanging"), "580")
    if mode != "plain":
        concrete, = catalog.xpath("w:num[@w:numId='1']")
        block = add(concrete, "lvlOverride", ilvl=0)
        if mode == "start":
            add(block, "startOverride", val=6)
        new = deepcopy(level)
        new.find(qn("w:numFmt")).set(qn("w:val"), "lowerRoman")
        new.find(qn("w:start")).set(qn("w:val"), "4")
        if mode == "mismatched-level":
            new.set(qn("w:ilvl"), "1")
        block.append(new)
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == [text for text, _ in BODY]
    catalog = doc.part.numbering_part.element
    assert catalog.xpath("w:abstractNum/w:lvl/w:numFmt")[0].get(qn("w:val")) == "decimal"
    assert not catalog.xpath("w:num[@w:numId='2']/w:lvlOverride")
    if mode == "plain":
        assert not catalog.xpath("w:num/w:lvlOverride")
    else:
        replacement, = catalog.xpath("w:num[@w:numId='1']/w:lvlOverride/w:lvl")
        assert replacement.get(qn("w:ilvl")) == ("1" if mode == "mismatched-level" else "0")
        assert replacement.find(qn("w:numFmt")).get(qn("w:val")) == "lowerRoman"
        assert replacement.find(qn("w:start")).get(qn("w:val")) == "4"
        override = catalog.xpath("w:num/w:lvlOverride/w:startOverride")
        assert [node.get(qn("w:val")) for node in override] == (["6"] if mode == "start" else [])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    plain = generate("plain")
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        with ZipFile(BytesIO(plain)) as source, ZipFile(BytesIO(data)) as control:
            assert source.namelist() == control.namelist()
            changed = {name for name in source.namelist() if source.read(name) != control.read(name)}
            assert changed == (set() if mode == "plain" else {"word/numbering.xml"})
        path = HERE / f"physical-numbering-level-replacement-{mode}.docx"
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("Concrete level replacement controls reproduce with exact untouched parts.")
