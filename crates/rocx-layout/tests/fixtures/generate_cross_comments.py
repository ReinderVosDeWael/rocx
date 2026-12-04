"""Create overlapping comment ranges across paragraphs and physical sheets."""

import argparse
from copy import deepcopy
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_direct_bookmarks import MAIN, W
from generate_keep_next import base_document, deterministic_docx

PARAGRAPHS = ("AA", "BC", "MID", "DE", "FG", "After")


def generate(mode):
    doc = base_document("Overlapping cross-paragraph comment ranges (#51)")
    doc.sections[0].page_height = Twips(780)
    runs = []
    for text in PARAGRAPHS:
        p = doc.add_paragraph()
        runs.append([p.add_run(ch) for ch in text])
    if mode != "plain":
        for start, end, note in ((0, 3, "First note"), (1, 4, "Second note")):
            comment = doc.add_comment([runs[start][1], runs[end][0]], note, "Editor", "ED")
            comment._element.set(qn("w:date"), "2000-01-01T00:00:00Z")
        tail = doc.comments.get(0).add_paragraph("With ")
        tail.add_run("emphasis").bold = True
        tail.add_run().add_break()
        tail.add_run("Next line")
    if mode == "section":
        barrier = doc.paragraphs[2]._p.get_or_add_pPr()
        barrier.append(deepcopy(doc.sections[-1]._sectPr))
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == list(PARAGRAPHS)
    with ZipFile(BytesIO(data)) as package:
        body = ET.fromstring(package.read(MAIN)).find(f"{W}body")
        markers = []
        for i, paragraph in enumerate(body.findall(f"{W}p")):
            offset = 0
            for node in paragraph:
                leaf = node.find(f"{W}commentReference")
                if leaf is not None:
                    markers.append((i, "commentReference", leaf.get(qn("w:id")), offset))
                if node.tag in (f"{W}commentRangeStart", f"{W}commentRangeEnd"):
                    markers.append((i, node.tag.removeprefix(W), node.get(qn("w:id")), offset))
                offset += sum(len(t.text or "") for t in node.findall(f"{W}t"))
        assert markers == ([] if mode == "plain" else [
            (0, "commentRangeStart", "0", 1),
            (1, "commentRangeStart", "1", 1),
            (3, "commentRangeEnd", "0", 1), (3, "commentReference", "0", 1),
            (4, "commentRangeEnd", "1", 1), (4, "commentReference", "1", 1),
        ])
    if mode != "plain":
        assert doc.comments.get(0).paragraphs[1].text == "With emphasis\nNext line"
        assert doc.comments.get(0).paragraphs[1].runs[1].bold is True


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in ("plain", "linked", "section"):
        data = generate(mode)
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-cross-comments-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Overlapping cross-paragraph comment controls reproduce.")
