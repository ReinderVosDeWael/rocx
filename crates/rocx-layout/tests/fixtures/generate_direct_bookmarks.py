"""Generate independent layout DOCX bookmark fixtures with python-docx."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

if __package__:
    from .generate_keep_next import W, base_document, deterministic_docx
else:
    from generate_keep_next import W, base_document, deterministic_docx

MAIN = "word/document.xml"
PREFIX, TEXT, SUFFIX, AFTER = "A😀 ", "Alpha Delta", " now", "After"
MODES = ("", "-plain", "-unmatched")


def marker(paragraph, tag, value, name=None):
    element = OxmlElement(f"w:{tag}")
    element.set(qn("w:id"), value)
    if name is not None:
        element.set(qn("w:name"), name)
    paragraph._p.append(element)


def generate(mode):
    doc = base_document("Physical direct bookmark fixture (#51)")
    doc.sections[0].page_height = Twips(800)
    paragraph = doc.add_paragraph(PREFIX)
    if mode != "-plain":
        marker(paragraph, "bookmarkStart", "7", "Destination")
    paragraph.add_run(TEXT)
    if not mode:
        marker(paragraph, "bookmarkEnd", "7")
    paragraph.add_run(SUFFIX)
    doc.add_paragraph(AFTER)
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    first, second = doc.paragraphs
    assert first.text[3:14] == TEXT
    assert [run.text for run in first.runs] == [PREFIX, TEXT, SUFFIX]
    assert second.text == AFTER
    with ZipFile(BytesIO(data)) as package:
        paragraph = ET.fromstring(package.read(MAIN)).find(f"{W}body/{W}p")
    assert [node.tag.split("}")[1] for node in paragraph] == {
        "": ["r", "bookmarkStart", "r", "bookmarkEnd", "r"],
        "-plain": ["r", "r", "r"],
        "-unmatched": ["r", "bookmarkStart", "r", "r"],
    }[mode]
    if mode != "-plain":
        assert paragraph[1].attrib == {f"{W}id": "7", f"{W}name": "Destination"}
    if not mode:
        assert paragraph[3].attrib == {f"{W}id": "7"}


def verify_marker_only(marked, other, remove):
    with ZipFile(BytesIO(marked)) as before, ZipFile(BytesIO(other)) as after:
        assert before.namelist() == after.namelist()
        for path in before.namelist():
            original = before.read(path)
            changed = after.read(path)
            if path == MAIN:
                root = ET.fromstring(original)
                paragraph = root.find(f"{W}body/{W}p")
                for tag in remove:
                    paragraph.remove(paragraph.find(f"{W}{tag}"))
                assert ET.tostring(root) == ET.tostring(ET.fromstring(changed))
            else:
                assert original == changed, path


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    generated = {mode: generate(mode) for mode in MODES}
    verify_marker_only(generated[""], generated["-plain"], ["bookmarkStart", "bookmarkEnd"])
    verify_marker_only(generated[""], generated["-unmatched"], ["bookmarkEnd"])
    for mode, data in generated.items():
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-direct-bookmark{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif data != path.read_bytes():
            parser.exit(1, f"{path.name}: bytes differ from independent regeneration\n")
    print("Bookmark fixtures match independent regeneration")
