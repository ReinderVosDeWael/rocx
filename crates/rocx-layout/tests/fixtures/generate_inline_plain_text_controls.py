"""Generate ordinary stored text in unbound inline text and drop-down controls."""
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
DROPDOWNS = {
    "physical-inline-dropdown-control.docx": ("Other", "Alpha Delta"),
    "physical-inline-dropdown-control-alt.docx": ("Unused", "Alpha Delta"),
    "physical-inline-dropdown-control-stale.docx": ("Other", "Stale cache"),
}


def generate(tag, other=None, cached="Alpha Delta"):
    title = "Inline plain-text control (#145)" if other is None else "Inline drop-down control (#54)"
    doc = base_document(title)
    paragraph = doc.add_paragraph("See ")
    wrapper = OxmlElement("w:sdt")
    props = OxmlElement("w:sdtPr")
    for name, value in (("alias", "Stored text"), ("tag", tag), ("id", "9")):
        prop = OxmlElement(f"w:{name}")
        prop.set(qn("w:val"), value)
        props.append(prop)
    if other is None:
        props.append(OxmlElement("w:text"))
    else:
        choices = OxmlElement("w:dropDownList")
        choices.set(qn("w:lastValue"), "selected")
        for label, value in (("Alpha Delta", "selected"), (other, "other")):
            item = OxmlElement("w:listItem")
            item.set(qn("w:displayText"), label)
            item.set(qn("w:value"), value)
            choices.append(item)
        props.append(choices)
    content = OxmlElement("w:sdtContent")
    content.append(paragraph.add_run(cached)._r)
    wrapper.append(props)
    wrapper.append(content)
    paragraph._p.append(wrapper)
    paragraph.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify_pair(original, alternate, old_xml, new_xml):
    with ZipFile(BytesIO(original)) as old, ZipFile(BytesIO(alternate)) as new:
        main = "word/document.xml"
        assert old.namelist() == new.namelist()
        assert {part for part in old.namelist() if old.read(part) != new.read(part)} == {main}
        assert old.read(main).replace(old_xml, new_xml) == new.read(main)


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
    verify_pair(original, alternate, b'<w:tag w:val="Original"/>', b'<w:tag w:val="Alternate"/>')
    dropdowns = {name: generate("Status", *spec) for name, spec in DROPDOWNS.items()}
    for name, (other, cached) in DROPDOWNS.items():
        paragraph, after = Document(BytesIO(dropdowns[name])).paragraphs
        assert after.text == "After"
        control, = paragraph._p.xpath("./w:sdt")
        choices, = control.findall(f"{qn('w:sdtPr')}/{qn('w:dropDownList')}")
        assert choices.get(qn("w:lastValue")) == "selected"
        assert [(item.get(qn("w:displayText")), item.get(qn("w:value"))) for item in choices] == [
            ("Alpha Delta", "selected"), (other, "other")
        ]
        assert control.find(f"{qn('w:sdtContent')}/{qn('w:r')}/{qn('w:t')}").text == cached
    original, alternate, stale = dropdowns.values()
    verify_pair(original, alternate, b'w:displayText="Other"', b'w:displayText="Unused"')
    verify_pair(original, stale, b"<w:t>Alpha Delta</w:t>", b"<w:t>Stale cache</w:t>")
    fixtures.update(dropdowns)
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
    print("Fixtures OK: direct text and drop-down controls, metadata alternates and stale selection")
