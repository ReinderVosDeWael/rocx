"""Independently check actual browser downloads from the DOCX demo smoke."""

from pathlib import Path
import sys
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document

MAIN = "word/document.xml"
WORD = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"


def payloads(path):
    with ZipFile(path) as package:
        names = package.namelist()
        assert len(names) == len(set(names)), path
        return {entry: package.read(entry) for entry in names}


def without_first_paragraph(xml):
    parser = ET.XMLParser(target=ET.TreeBuilder(insert_comments=True, insert_pis=True))
    document = ET.fromstring(xml, parser=parser)
    body = document.find(f"{WORD}body")
    assert body is not None and body[0].tag == f"{WORD}p"
    del body[0]
    return ET.canonicalize(ET.tostring(document), with_comments=True)


def main(directory):
    fixture = (
        Path(__file__).resolve().parents[3]
        / "crates/rocx-layout/tests/fixtures/working-text.docx"
    )
    original = fixture.read_bytes()
    for name in ("original", "after-cancel"):
        assert (directory / f"{name}.docx").read_bytes() == original, name
    assert (directory / "after-rejection.docx").read_bytes() == (
        directory / "delete.docx"
    ).read_bytes()

    expected_original = ["Ae\u0301😀B", "Keep", "", "two runs", "one\ntwo"]
    assert [p.text for p in Document(fixture).paragraphs] == expected_original
    other_payloads = payloads(fixture)
    original_document = without_first_paragraph(other_payloads.pop(MAIN))
    for name, first in (
        ("insert", "Ae\u0301😀 small wordsB"),
        ("replace", "Ao\u0301😀 small wordsB"),
        ("delete", "Ao\u0301😀 small words"),
    ):
        path = directory / f"{name}.docx"
        assert [p.text for p in Document(path).paragraphs] == [first, *expected_original[1:]], name
        edited_payloads = payloads(path)
        assert without_first_paragraph(edited_payloads.pop(MAIN)) == original_document, name
        assert edited_payloads == other_payloads, name
    print("Firefox DOCX downloads: insert, replace, delete, rollback, cancel, and unchanged content outside the edited paragraph")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
