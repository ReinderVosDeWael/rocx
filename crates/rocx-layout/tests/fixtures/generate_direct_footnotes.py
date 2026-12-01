"""Build an independent direct footnote package with python-docx."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import CONTENT_TYPE as CT, RELATIONSHIP_TYPE as RT
from docx.opc.packuri import PackURI
from docx.opc.part import Part
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips
from lxml.etree import tostring

from generate_keep_next import base_document, deterministic_docx

FIXTURES = {
    "physical-direct-footnote.docx": "Note",
    "physical-direct-footnote-long.docx": "Alpha Delta",
}
PART = "word/footnotes.xml"


def generate(text):
    doc = base_document("Guarded direct footnote fixture (#147)")
    doc.sections[0].page_height = Twips(1300)
    doc.add_paragraph("Before")
    add_reference(doc.add_paragraph("Ref"), "1")
    doc.add_paragraph("After")
    attach_notes(doc, [("1", text)])
    return deterministic_docx(doc)


def add_reference(paragraph, id_):
    reference = OxmlElement("w:footnoteReference")
    reference.set(qn("w:id"), id_)
    paragraph.add_run()._r.append(reference)


def note_element(id_, text):
    note = OxmlElement("w:footnote")
    note.set(qn("w:id"), id_)
    paragraph = OxmlElement("w:p")
    marker = OxmlElement("w:r")
    marker.append(OxmlElement("w:footnoteRef"))
    paragraph.append(marker)
    run = OxmlElement("w:r")
    label = OxmlElement("w:t")
    label.set(qn("xml:space"), "preserve")
    label.text = f" {text}"
    run.append(label)
    paragraph.append(run)
    note.append(paragraph)
    return note


def attach_notes(doc, entries):
    footnotes = OxmlElement("w:footnotes")
    for id_, text in entries:
        footnotes.append(note_element(id_, text))
    part = Part(PackURI(f"/{PART}"), CT.WML_FOOTNOTES, tostring(footnotes), doc.part.package)
    doc.part.relate_to(part, RT.FOOTNOTES)


def verify():
    fixtures = {name: generate(text) for name, text in FIXTURES.items()}
    for name, text in FIXTURES.items():
        doc = Document(BytesIO(fixtures[name]))
        assert [p.text for p in doc.paragraphs] == ["Before", "Ref", "After"]
        ref, = doc.paragraphs[1]._p.xpath("./w:r/w:footnoteReference")
        assert ref.get(qn("w:id")) == "1"
        note = doc.part.part_related_by(RT.FOOTNOTES)
        assert note.content_type == CT.WML_FOOTNOTES
        assert str(note.partname) == f"/{PART}"
        assert b"<w:footnoteRef/>" in note.blob and f"> {text}<".encode() in note.blob
    original, longer = fixtures.values()
    with ZipFile(BytesIO(original)) as old, ZipFile(BytesIO(longer)) as new:
        assert old.namelist() == new.namelist()
        assert {part for part in old.namelist() if old.read(part) != new.read(part)} == {PART}
    return fixtures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for name, data in verify().items():
        fixture = Path(__file__).with_name(name)
        if args.generate:
            fixture.write_bytes(data)
        elif fixture.read_bytes() != data:
            parser.exit(1, f"{name} differs from independent regeneration\n")
    print("Fixtures OK: the two packages differ only in footnote story text")
