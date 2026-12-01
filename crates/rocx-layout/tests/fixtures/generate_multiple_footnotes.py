"""Verify pagination fixtures whose body references and entry order differ."""
import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_direct_footnotes import PART, add_reference, attach_notes
from generate_keep_next import base_document, deterministic_docx

FIXTURES = {
    "physical-multiple-footnotes.docx": "Text",
    "physical-multiple-footnotes-spill.docx": "Alpha Delta",
    "physical-multiple-footnotes-repaint.docx": "New",
}


def generate(second):
    doc = base_document("Multiple direct footnotes (#152)")
    doc.sections[0].page_height = Twips(1700)
    add_reference(doc.add_paragraph("One"), "9")
    add_reference(doc.add_paragraph("Two"), "2")
    doc.add_paragraph("After")
    attach_notes(doc, [("2", second), ("9", "Note")])
    return deterministic_docx(doc)


def verify():
    fixtures = {name: generate(text) for name, text in FIXTURES.items()}
    baseline = next(iter(fixtures.values()))
    for name, second in FIXTURES.items():
        data = fixtures[name]
        document = Document(BytesIO(data))
        assert [p.text for p in document.paragraphs] == ["One", "Two", "After"]
        refs = document._element.xpath("./w:body/w:p/w:r/w:footnoteReference")
        assert [node.get(qn("w:id")) for node in refs] == ["9", "2"]
        part = document.part.part_related_by(RT.FOOTNOTES)
        entries = list(ET.fromstring(part.blob))
        assert [entry.get(qn("w:id")) for entry in entries] == ["2", "9"]
        assert [next(entry.iter(qn("w:t"))).text for entry in entries] == [" " + second, " Note"]
        with ZipFile(BytesIO(baseline)) as old, ZipFile(BytesIO(data)) as current:
            assert old.namelist() == current.namelist()
            assert {member for member in old.namelist() if old.read(member) != current.read(member)} == (
                set() if data == baseline else {PART}
            )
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
    print("Fixtures OK: only the second referenced footnote's stored text changes")
