"""Generate one direct Office Math fraction and independently authored controls."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_direct_bookmarks import MAIN, W
from generate_keep_next import base_document, deterministic_docx

MODES = ("stacked", "linear", "mixed", "literal", "spill", "small")
M = "{http://schemas.openxmlformats.org/officeDocument/2006/math}"


def fraction(mode):
    math, expression = OxmlElement("m:oMath"), OxmlElement("m:f")
    math.append(expression)
    if mode == "linear":
        properties = OxmlElement("m:fPr")
        kind = OxmlElement("m:type")
        kind.set(qn("m:val"), "lin")
        properties.append(kind)
        expression.append(properties)
    for role, text in (("num", "12"), ("den", "345")):
        operand = OxmlElement(f"m:{role}")
        run, value = OxmlElement("m:r"), OxmlElement("m:t")
        value.text = text
        value.set(qn("xml:space"), "preserve")
        run.append(value)
        operand.append(run)
        expression.append(operand)
    return math


def generate(mode):
    doc = base_document("Direct inline Office Math fraction controls (#56)")
    doc.sections[0].page_height = Twips(720 if mode == "spill" else 2400)
    if mode == "small":
        value = doc.settings.element.find(f"{M}mathPr/{M}smallFrac")
        value.set(qn("m:val"), "1")
    doc.add_paragraph("Before")
    body = doc.add_paragraph("12/345" if mode == "literal" else "")
    if mode == "mixed":
        body.add_run("Value: ")
    if mode != "literal":
        body._p.append(fraction(mode))
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, mode):
    before, math, after = Document(BytesIO(data)).paragraphs
    assert (before.text, after.text) == ("Before", "After")
    assert math.text == {"literal": "12/345", "mixed": "Value: "}.get(mode, "")
    with ZipFile(BytesIO(data)) as package:
        body = ET.fromstring(package.read(MAIN)).find(f"{W}body")
        equations = body[1].findall(f"{M}oMath/{M}f")
        if mode == "literal":
            assert not equations
            return
        expression, = equations
        assert expression.find(f"{M}num/{M}r/{M}t").text == "12"
        assert expression.find(f"{M}den/{M}r/{M}t").text == "345"
        style = expression.find(f"{M}fPr/{M}type")
        assert (style.get(f"{M}val") if style is not None else None) == ("lin" if mode == "linear" else None)
        settings = ET.fromstring(package.read("word/settings.xml"))
        assert settings.find(f"{M}mathPr/{M}smallFrac").get(f"{M}val") == ("1" if mode == "small" else "0")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-math-fraction-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Office Math fraction controls reproduce with independent OMML readback.")
