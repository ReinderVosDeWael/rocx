"""Generate ordinary stored text in an unbound inline content control."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_keep_next import base_document, deterministic_docx

FIXTURES = {
    "physical-inline-plain-text-control.docx": "Original",
    "physical-inline-plain-text-control-alt.docx": "Alternate",
}


def generate(tag):
    doc = base_document("Inline plain-text control (#145)")
    paragraph = doc.add_paragraph("See ")
    wrapper = OxmlElement("w:sdt")
    props = OxmlElement("w:sdtPr")
    for name, value in (("alias", "Stored text"), ("tag", tag), ("id", "9"), ("text", None)):
        prop = OxmlElement(f"w:{name}")
        if value is not None:
            prop.set(qn("w:val"), value)
        props.append(prop)
    content = OxmlElement("w:sdtContent")
    content.append(paragraph.add_run("Alpha Delta")._r)
    wrapper.append(props)
    wrapper.append(content)
    paragraph._p.append(wrapper)
    paragraph.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify():
    fixtures = {name: generate(tag) for name, tag in FIXTURES.items()}
    for name, tag in FIXTURES.items():
        paragraph, after = Document(BytesIO(fixtures[name])).paragraphs
        assert after.text == "After"
        control, = paragraph._p.xpath("./w:sdt")
        assert control.find(f"{qn('w:sdtPr')}/{qn('w:tag')}").get(qn("w:val")) == tag
        assert control.find(f"{qn('w:sdtPr')}/{qn('w:text')}") is not None
        assert control.find(f"{qn('w:sdtContent')}/{qn('w:r')}/{qn('w:t')}").text == "Alpha Delta"
    original, alternate = fixtures.values()
    with ZipFile(BytesIO(original)) as old, ZipFile(BytesIO(alternate)) as new:
        main = "word/document.xml"
        assert old.namelist() == new.namelist()
        assert {part for part in old.namelist() if old.read(part) != new.read(part)} == {main}
        assert old.read(main).replace(b'<w:tag w:val="Original"/>', b'<w:tag w:val="Alternate"/>') == new.read(main)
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
    print("Fixtures OK: direct plain-text control, tag-only alternate")
