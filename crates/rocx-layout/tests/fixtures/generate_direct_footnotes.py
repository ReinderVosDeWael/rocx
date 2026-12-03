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
from lxml.etree import fromstring, tostring

from generate_keep_next import base_document, deterministic_docx

FIXTURES = {
    "physical-direct-footnote.docx": ("Note",),
    "physical-direct-footnote-long.docx": ("Alpha Delta",),
    "physical-footnote-paragraphs.docx": ("Note", "Delta"),
    "physical-footnote-hard-break.docx": ("Note\nDelta",),
    "physical-footnote-paragraphs-overflow.docx": ("Note", "Alpha", "Beta", "Delta", "End"),
}
PART = "word/footnotes.xml"


def generate(paragraphs):
    doc = base_document("Guarded direct footnote fixture (#147)")
    doc.sections[0].page_height = Twips(1300)
    doc.add_paragraph("Before")
    add_reference(doc.add_paragraph("Ref"), "1")
    doc.add_paragraph("After")
    attach_notes(doc, [("1", paragraphs)])
    return deterministic_docx(doc)


def add_reference(paragraph, id_):
    reference = OxmlElement("w:footnoteReference")
    reference.set(qn("w:id"), id_)
    paragraph.add_run()._r.append(reference)


def note_element(id_, text):
    note = OxmlElement("w:footnote")
    note.set(qn("w:id"), id_)
    paragraphs = (text,) if isinstance(text, str) else text
    for index, value in enumerate(paragraphs):
        paragraph = OxmlElement("w:p")
        if index == 0:
            marker = OxmlElement("w:r")
            marker.append(OxmlElement("w:footnoteRef"))
            paragraph.append(marker)
        run = OxmlElement("w:r")
        for row, text in enumerate(value.split("\n")):
            if row:
                run.append(OxmlElement("w:br"))
            label = OxmlElement("w:t")
            if index == row == 0:
                label.set(qn("xml:space"), "preserve")
                text = f" {text}"
            label.text = text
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
    fixtures = {name: generate(paragraphs) for name, paragraphs in FIXTURES.items()}
    baseline = "physical-direct-footnote.docx"
    for name, paragraphs in FIXTURES.items():
        doc = Document(BytesIO(fixtures[name]))
        assert [p.text for p in doc.paragraphs] == ["Before", "Ref", "After"]
        ref, = doc.paragraphs[1]._p.xpath("./w:r/w:footnoteReference")
        assert ref.get(qn("w:id")) == "1"
        note = doc.part.part_related_by(RT.FOOTNOTES)
        assert note.content_type == CT.WML_FOOTNOTES
        assert str(note.partname) == f"/{PART}"
        (entry,) = fromstring(note.blob)
        assert entry.tag == qn("w:footnote") and entry.get(qn("w:id")) == "1"
        assert [child.tag for child in entry] == [qn("w:p")] * len(paragraphs)
        expected = (" " + paragraphs[0], *paragraphs[1:])
        for index, (p, text) in enumerate(zip(entry, expected, strict=True)):
            assert [node.text for node in p.iter(qn("w:t"))] == text.split("\n")
            assert len(list(p.iter(qn("w:br")))) == text.count("\n")
            assert len(list(p.iter(qn("w:footnoteRef")))) == (1 if index == 0 else 0)
        with ZipFile(BytesIO(fixtures[baseline])) as old, ZipFile(BytesIO(fixtures[name])) as new:
            assert old.namelist() == new.namelist()
            changed = {part for part in old.namelist() if old.read(part) != new.read(part)}
            assert changed == (set() if name == baseline else {PART})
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
    print("Fixtures OK: the packages differ only in the footnote story")
