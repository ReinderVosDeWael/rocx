"""Generate paired direct bold revisions and their untracked controls (#54)."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from lxml import etree

from generate_keep_next import base_document, deterministic_docx

MAIN = "word/document.xml"


def generate(current, previous=None):
    doc = base_document("Guarded direct bold format revision (#54)")
    defaults, run_default, props, fonts = (
        OxmlElement(f"w:{tag}") for tag in ("docDefaults", "rPrDefault", "rPr", "rFonts")
    )
    fonts.set(qn("w:ascii"), "DejaVu Sans")
    fonts.set(qn("w:hAnsi"), "DejaVu Sans")
    props.append(fonts)
    run_default.append(props)
    defaults.append(run_default)
    doc.styles.element.insert(0, defaults)
    doc.add_paragraph("Before")
    paragraph = doc.add_paragraph("See ")
    run = paragraph.add_run("Alpha Delta")
    run.bold = current
    if previous is not None:
        change = OxmlElement("w:rPrChange")
        change.set(qn("w:id"), "8")
        change.set(qn("w:author"), "Casey")
        prior = OxmlElement("w:rPr")
        bold = OxmlElement("w:b")
        bold.set(qn("w:val"), "1" if previous else "0")
        prior.append(bold)
        change.append(prior)
        run._r.rPr.append(change)
    paragraph.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(tracked, control, current):
    paragraph = Document(BytesIO(tracked)).paragraphs[1]
    assert paragraph.text == "See Alpha Delta now"
    run = paragraph.runs[1]
    assert run.bold is current
    change, = run._r.xpath("./w:rPr/w:rPrChange")
    assert change.get(qn("w:id")) == "8"
    assert change.get(qn("w:author")) == "Casey"
    assert change.find(f"{qn('w:rPr')}/{qn('w:b')}").get(qn("w:val")) == ("0" if current else "1")
    with ZipFile(BytesIO(tracked)) as a, ZipFile(BytesIO(control)) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [MAIN]
        tree = etree.fromstring(a.read(MAIN))
        element, = tree.findall(f".//{qn('w:rPrChange')}")
        element.getparent().remove(element)
        assert etree.tostring(tree, method="c14n") == etree.tostring(
            etree.fromstring(b.read(MAIN)), method="c14n"
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for current, label in ((False, "regular"), (True, "bold")):
        tracked, control = generate(current, not current), generate(current)
        verify(tracked, control, current)
        for suffix, data in (("tracked", tracked), ("control", control)):
            path = Path(__file__).with_name(f"physical-format-revision-{label}-{suffix}.docx")
            if args.generate:
                path.write_bytes(data)
            elif path.read_bytes() != data:
                parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Format revision controls reproduce both directions of direct bold changes.")
