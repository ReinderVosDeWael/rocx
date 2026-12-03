"""Generate plain stored field results without using a Word evaluator."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_keep_next import base_document, deterministic_docx

FIXTURES = {
    "physical-stored-simple-field.docx": "DATE",
    "physical-stored-simple-field-alt.docx": "TIME",
    "physical-stored-simple-field-title.docx": "TITLE",
    "physical-stored-simple-field-locked-page.docx": "PAGE",
    "physical-stored-simple-field-locked-numpages.docx": "NUMPAGES",
    "physical-stored-simple-field-unlocked-page.docx": "PAGE",
}


def generate(instruction, *, locked):
    doc = base_document("Guarded stored simple field fixture (#141)")
    paragraph = doc.add_paragraph("See ")
    field = OxmlElement("w:fldSimple")
    field.set(qn("w:instr"), instruction)
    if locked:
        field.set(qn("w:fldLock"), "1")
    field.append(paragraph.add_run("Alpha Delta")._r)
    paragraph._p.append(field)
    paragraph.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify():
    def is_locked(name):
        return "-locked-" in name

    fixtures = {name: generate(instruction, locked=is_locked(name)) for name, instruction in FIXTURES.items()}
    for name, instruction in FIXTURES.items():
        doc = Document(BytesIO(fixtures[name]))
        paragraph, after = doc.paragraphs
        assert after.text == "After"
        field, = paragraph._p.xpath("./w:fldSimple")
        assert field.get(qn("w:instr")) == instruction
        assert field.get(qn("w:fldLock")) == ("1" if is_locked(name) else None)
        assert [node.text for node in field.findall(f"{qn('w:r')}/{qn('w:t')}")] == ["Alpha Delta"]
        assert doc.core_properties.title != "Alpha Delta"
    main = "word/document.xml"
    with ZipFile(BytesIO(fixtures["physical-stored-simple-field.docx"])) as old:
        for name, instruction in FIXTURES.items():
            if instruction == "DATE":
                continue
            with ZipFile(BytesIO(fixtures[name])) as new:
                assert old.namelist() == new.namelist()
                assert {part for part in old.namelist() if old.read(part) != new.read(part)} == {main}
                attrs = f'w:instr="{instruction}"' + (' w:fldLock="1"' if is_locked(name) else "")
                assert old.read(main).replace(b'w:instr="DATE"', attrs.encode(), 1) == new.read(main)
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
    print("Fixtures OK: the inert field instruction differs; stored results are identical")
