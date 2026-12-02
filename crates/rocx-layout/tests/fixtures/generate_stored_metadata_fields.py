"""Build independent complex metadata field cache and PAGE rejection fixtures."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_keep_next import base_document, deterministic_docx


def generate(instruction):
    doc = base_document("Live title (not the cache)")
    doc.core_properties.author = "Live author (not the cache)"
    doc.core_properties.subject = "Live subject (not the cache)"
    paragraph = doc.add_paragraph("See ")

    def marker(kind):
        node = OxmlElement("w:fldChar")
        node.set(qn("w:fldCharType"), kind)
        paragraph.add_run()._r.append(node)

    marker("begin")
    code = OxmlElement("w:instrText")
    code.set(qn("xml:space"), "preserve")
    code.text = f" {instruction} "
    paragraph.add_run()._r.append(code)
    marker("separate")
    paragraph.add_run("Alpha ")
    paragraph.add_run("Delta")
    marker("end")
    paragraph.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify():
    fixtures = {}
    for suffix, instruction in (("", "AUTHOR"), ("-alt", "TITLE"), ("-page", "PAGE")):
        name = f"physical-stored-metadata-field{suffix}.docx"
        data = fixtures[name] = generate(instruction)
        doc = Document(BytesIO(data))
        field, after = doc.paragraphs
        assert (field.text, after.text) == ("See Alpha Delta now", "After")
        assert field._p.xpath("./w:r/w:instrText/text()") == [f" {instruction} "]
        assert field._p.xpath("./w:r/w:fldChar/@w:fldCharType") == ["begin", "separate", "end"]
        assert doc.core_properties.author == "Live author (not the cache)"
        assert doc.core_properties.title == "Live title (not the cache)"
    original, alternate, page = fixtures.values()
    main = "word/document.xml"
    for variant, token in ((alternate, b" TITLE "), (page, b" PAGE ")):
        with ZipFile(BytesIO(original)) as left, ZipFile(BytesIO(variant)) as right:
            assert left.namelist() == right.namelist()
            assert {part for part in left.namelist() if left.read(part) != right.read(part)} == {main}
            assert left.read(main).replace(b" AUTHOR ", token, 1) == right.read(main)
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
    print("Fixtures OK: only the instruction changes; stored text differs from live metadata")
