"""Create a clean locked simple field with one nested RGB result."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import RGBColor, Twips

from generate_direct_bookmarks import MAIN, W
from generate_keep_next import base_document, deterministic_docx

MODES = ("literal", "nested", "dirty", "unlocked", "toc", "raw", "deep")
RGB = (32, 80, 176)


def simple(code, *, locked=True, dirty=False):
    node = OxmlElement("w:fldSimple")
    node.set(qn("w:instr"), code)
    node.set(qn("w:fldLock"), "1" if locked else "0")
    node.set(qn("w:dirty"), "1" if dirty else "0")
    return node


def generate(mode):
    doc = base_document("Nested simple field cache controls (#52)")
    doc.sections[0].page_width = Twips(2400)
    p = doc.add_paragraph()
    prefix = p.add_run("A ")
    date = p.add_run("1999")
    date.font.color.rgb = RGBColor(*RGB)
    suffix = p.add_run(" Z")
    if mode != "literal":
        outer = simple("TITLE")
        code = {"toc": "TOC", "raw": "UNKNOWN"}.get(mode, "DATE")
        inner = simple(code, locked=mode != "unlocked", dirty=mode == "dirty")
        p._p.append(outer)
        outer.append(prefix._r)
        outer.append(inner)
        if mode == "deep":
            child = simple("TIME")
            inner.append(child)
            child.append(date._r)
        else:
            inner.append(date._r)
        outer.append(suffix._r)
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, mode):
    assert Document(BytesIO(data)).paragraphs[1].text == "After"
    with ZipFile(BytesIO(data)) as package:
        body = ET.fromstring(package.read(MAIN)).find(f"{W}body")
        assert "".join(t.text for t in body[0].iter(f"{W}t")) == "A 1999 Z"
        colors = list(body[0].iter(f"{W}color"))
        assert [color.get(qn("w:val")) for color in colors] == ["2050B0"]
        fields = list(body[0].iter(f"{W}fldSimple"))
        assert len(fields) == (0 if mode == "literal" else 3 if mode == "deep" else 2)
        if fields:
            assert fields[0].get(qn("w:instr")) == "TITLE"
            assert fields[1].get(qn("w:dirty")) == ("1" if mode == "dirty" else "0")
            assert fields[1].get(qn("w:fldLock")) == ("0" if mode == "unlocked" else "1")
            assert fields[1].get(qn("w:instr")) == {"toc": "TOC", "raw": "UNKNOWN"}.get(mode, "DATE")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-nested-cache-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Nested simple field controls reproduce with independent XML readback.")
