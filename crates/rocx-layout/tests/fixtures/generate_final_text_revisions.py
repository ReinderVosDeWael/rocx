"""Generate direct tracked text revisions for a read-only final view."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_keep_next import base_document, deterministic_docx

FIXTURES = {
    "physical-final-text-revisions.docx": ("Casey", "Dropped"),
    "physical-final-text-revisions-alt.docx": ("Taylor", "Another deleted value"),
}


def generate(author, deleted):
    doc = base_document("Guarded final-text revisions (#143)")
    paragraph = doc.add_paragraph("See ")
    for node, child, text, identifier in (
        ("del", "delText", deleted, "8"),
        ("ins", "t", "Alpha Delta", "9"),
    ):
        revision = OxmlElement(f"w:{node}")
        revision.set(qn("w:id"), identifier)
        revision.set(qn("w:author"), author)
        run = OxmlElement("w:r")
        value = OxmlElement(f"w:{child}")
        value.text = text
        run.append(value)
        revision.append(run)
        paragraph._p.append(revision)
    paragraph.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify():
    fixtures = {name: generate(*values) for name, values in FIXTURES.items()}
    for name, (author, deleted) in FIXTURES.items():
        paragraph, after = Document(BytesIO(fixtures[name])).paragraphs
        assert after.text == "After"
        delete, insert = paragraph._p.xpath("./w:del | ./w:ins")
        assert [node.get(qn("w:author")) for node in (delete, insert)] == [author, author]
        assert delete.find(f"{qn('w:r')}/{qn('w:delText')}").text == deleted
        assert insert.find(f"{qn('w:r')}/{qn('w:t')}").text == "Alpha Delta"
    main = "word/document.xml"
    original, alternate = fixtures.values()
    with ZipFile(BytesIO(original)) as old, ZipFile(BytesIO(alternate)) as new:
        assert old.namelist() == new.namelist()
        assert {part for part in old.namelist() if old.read(part) != new.read(part)} == {main}
        assert old.read(main).replace(b'author="Casey"', b'author="Taylor"').replace(
            b">Dropped<", b">Another deleted value<"
        ) == new.read(main)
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
    print("Fixtures OK: revision author and deleted text differ, final text is unchanged")
