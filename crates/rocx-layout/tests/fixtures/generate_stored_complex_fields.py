"""Build independent clean DATE/TIME and dirty complex field fixtures."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_keep_next import base_document, deterministic_docx


def generate(instruction, dirty):
    doc = base_document("Guarded stored complex field fixture (#52)")
    paragraph = doc.add_paragraph("See ")

    def marker(kind):
        node = OxmlElement("w:fldChar")
        node.set(qn("w:fldCharType"), kind)
        if kind == "begin":
            node.set(qn("w:dirty"), str(int(dirty)))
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
    for suffix, instruction, dirty in (("", "DATE", False), ("-alt", "TIME", False), ("-dirty", "DATE", True)):
        name = f"physical-stored-complex-field{suffix}.docx"
        data = fixtures[name] = generate(instruction, dirty)
        paragraph, after = Document(BytesIO(data)).paragraphs
        assert (paragraph.text, after.text) == ("See Alpha Delta now", "After")
        assert paragraph._p.xpath("./w:r/w:instrText/text()") == [f" {instruction} "]
        assert paragraph._p.xpath("./w:r/w:fldChar/@w:fldCharType") == ["begin", "separate", "end"]
        assert paragraph._p.xpath("./w:r/w:fldChar/@w:dirty") == [str(int(dirty))]
    original, alternate, dirty = fixtures.values()
    main = "word/document.xml"
    for variant, old, new in ((alternate, b" DATE ", b" TIME "), (dirty, b'w:dirty="0"', b'w:dirty="1"')):
        with ZipFile(BytesIO(original)) as left, ZipFile(BytesIO(variant)) as right:
            assert left.namelist() == right.namelist()
            assert {part for part in left.namelist() if left.read(part) != right.read(part)} == {main}
            assert left.read(main).replace(old, new, 1) == right.read(main)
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
    print("Fixtures OK: identical stored text under a different instruction or dirty flag")
