"""Generate a complex field with one clean locked nested complex result."""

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

MODES = ("nested", "literal", "dirty", "unlocked", "missing-inner-end")
TOKENS = ["begin", "separate", "begin", "separate", "end", "end"]


def mark(p, kind, **flags):
    leaf = OxmlElement("w:fldChar")
    leaf.set(qn("w:fldCharType"), kind)
    for key, value in flags.items():
        leaf.set(qn(f"w:{key}"), value)
    p.add_run()._r.append(leaf)


def begin(p, instruction, *, locked=True, dirty=False):
    mark(p, "begin", fldLock="1" if locked else "0", dirty="1" if dirty else "0")
    code = OxmlElement("w:instrText")
    code.set(qn("xml:space"), "preserve")
    code.text = f" {instruction} "
    p.add_run()._r.append(code)
    mark(p, "separate")


def generate(mode):
    doc = base_document("Nested complex field cache controls (#52)")
    doc.sections[0].page_width = Twips(2400)
    p = doc.add_paragraph()
    if mode != "literal":
        begin(p, "TITLE")
    p.add_run("A ")
    if mode != "literal":
        begin(p, "DATE", locked=mode != "unlocked", dirty=mode == "dirty")
    p.add_run("1987").font.color.rgb = RGBColor(192, 32, 48)
    if mode not in ("literal", "missing-inner-end"):
        mark(p, "end")
    p.add_run(" Z")
    if mode != "literal":
        mark(p, "end")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, mode):
    assert [p.text for p in Document(BytesIO(data)).paragraphs] == ["A 1987 Z", "After"]
    with ZipFile(BytesIO(data)) as package:
        p = ET.fromstring(package.read(MAIN)).find(f"{W}body/{W}p")
        assert [n.text for n in p.iter(f"{W}instrText")] == ([] if mode == "literal" else [" TITLE ", " DATE "])
        markers = list(p.iter(f"{W}fldChar"))
        expected = [] if mode == "literal" else TOKENS[:-1] if mode == "missing-inner-end" else TOKENS
        assert [n.get(qn("w:fldCharType")) for n in markers] == expected
        if markers:
            assert markers[2].get(qn("w:dirty")) == ("1" if mode == "dirty" else "0")
            assert markers[2].get(qn("w:fldLock")) == ("0" if mode == "unlocked" else "1")
        color, = p.iter(f"{W}color")
        assert color.get(qn("w:val")) == "C02030"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-nested-complex-cache-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Nested complex field controls reproduce with independent XML readback.")
