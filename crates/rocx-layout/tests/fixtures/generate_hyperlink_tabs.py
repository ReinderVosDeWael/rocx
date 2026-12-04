"""Isolate a standalone tab in a direct body hyperlink with a left stop."""

import argparse
from io import BytesIO
from pathlib import Path

from docx import Document
from docx.enum.text import WD_TAB_ALIGNMENT
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_keep_next import base_document, deterministic_docx

TARGET = "https://example.invalid/tab"
MODES = ("plain", "left", "unset", "right")


def generate(mode):
    doc = base_document("Physical external hyperlink tab controls (#51)")
    doc.sections[0].page_width = Twips(2400)
    paragraph = doc.add_paragraph("Go ")
    if mode != "unset":
        alignment = WD_TAB_ALIGNMENT.RIGHT if mode == "right" else WD_TAB_ALIGNMENT.LEFT
        paragraph.paragraph_format.tab_stops.add_tab_stop(Twips(640), alignment)
    a = paragraph.add_run("A")
    tab = paragraph.add_run("\t")
    b = paragraph.add_run("B")
    if mode != "plain":
        link = OxmlElement("w:hyperlink")
        link.set(qn("r:id"), doc.part.relate_to(TARGET, RT.HYPERLINK, is_external=True))
        for run in (a, tab, b):
            link.append(run._r)
        paragraph._p.append(link)
    paragraph.add_run(" end")
    doc.add_paragraph("After")
    source = deterministic_docx(doc)
    para, after = Document(BytesIO(source)).paragraphs
    assert (para.text, after.text) == ("Go A\tB end", "After")
    if mode != "unset":
        stop, = para.paragraph_format.tab_stops
        assert (stop.position.twips, stop.alignment) == (640, alignment)
    else:
        assert not para.paragraph_format.tab_stops
    if mode != "plain":
        link, = para.hyperlinks
        assert link.url == TARGET
        assert [r.text for r in link.runs] == ["A", "\t", "B"]
    return source


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        path = Path(__file__).with_name(f"physical-hyperlink-tab-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Hyperlink tab fixtures reproduce with a guarded explicit left stop.")
