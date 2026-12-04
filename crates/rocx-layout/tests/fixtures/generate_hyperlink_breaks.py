"""Isolate an ordinary hard line break inside a direct external hyperlink."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.text import WD_BREAK
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_direct_hyperlinks import MAIN, MAIN_RELS, REL
from generate_keep_next import W, base_document, deterministic_docx

TARGET = "https://example.invalid/line-break"
MODES = ("plain", "line", "page")


def generate(mode):
    doc = base_document("Physical external hyperlink break controls (#51)")
    paragraph = doc.add_paragraph("See ")
    left = paragraph.add_run("Alpha")
    br = paragraph.add_run()
    br.add_break(WD_BREAK.PAGE if mode == "page" else WD_BREAK.LINE)
    right = paragraph.add_run("Delta")
    if mode != "plain":
        link = OxmlElement("w:hyperlink")
        link.set(qn("r:id"), doc.part.relate_to(TARGET, RT.HYPERLINK, is_external=True))
        for run in (left, br, right):
            link.append(run._r)
        paragraph._p.append(link)
    paragraph.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    paragraph, after = doc.paragraphs
    assert after.text == "After"
    assert paragraph.text == "See Alpha" + ("" if mode == "page" else "\n") + "Delta now"
    if mode == "plain":
        assert not paragraph.hyperlinks
        return
    link, = paragraph.hyperlinks
    assert link.url == TARGET
    with ZipFile(BytesIO(data)) as zip_file:
        body = ET.fromstring(zip_file.read(MAIN)).find(f"{W}body")
        marked = body.find(f"{W}p/{W}hyperlink")
        assert [c.tag for r in marked for c in r] == [f"{W}t", f"{W}br", f"{W}t"]
        assert marked[1][0].attrib == ({f"{W}type": "page"} if mode == "page" else {})
        rels = ET.fromstring(zip_file.read(MAIN_RELS))
        relationship, = rels.findall(f"{REL}Relationship[@Id='{marked.get(qn('r:id'))}']")
        assert relationship.get("Target") == TARGET
        assert relationship.get("TargetMode") == "External"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-hyperlink-break-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Hyperlink break controls reproduce with exact relationship and run structure.")
