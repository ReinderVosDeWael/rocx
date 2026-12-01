"""Generate and verify independent DOCX logical-numbering fixtures."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.enum.section import WD_SECTION_START
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt

ROOT = Path(__file__).parent


def generate(restart):
    doc = Document()
    for rel in list(doc.part.rels.values()):
        if rel.reltype.rsplit("/", 1)[-1] in {"settings", "stylesWithEffects"}:
            doc.part.drop_rel(rel.rId)
    defaults = doc.styles.element.find(qn("w:docDefaults"))
    defaults.getparent().remove(defaults)
    doc.styles["Normal"].font.size = Pt(12)
    first = doc.sections[0]
    first.page_width, first.page_height = Pt(200), Pt(300)
    first.top_margin = first.bottom_margin = first.left_margin = first.right_margin = Pt(20)
    first.start_type = WD_SECTION_START.NEW_PAGE
    props = first._sectPr
    props.remove(props.find(qn("w:docGrid")))
    doc.add_paragraph("Alpha first")
    doc.add_paragraph("Alpha second").paragraph_format.page_break_before = True
    second = doc.add_section(WD_SECTION_START.NEW_PAGE)
    numbers = OxmlElement("w:pgNumType")
    numbers.set(qn("w:fmt"), "lowerRoman")
    if restart is not None:
        numbers.set(qn("w:start"), str(restart))
    second._sectPr.insert_element_before(numbers, "w:cols")
    doc.add_paragraph("Beta first")
    doc.add_paragraph("Beta second").paragraph_format.page_break_before = True
    third = doc.add_section(WD_SECTION_START.NEW_PAGE)
    third._sectPr.remove(third._sectPr.find(qn("w:pgNumType")))
    doc.add_paragraph("Gamma")

    raw, result = BytesIO(), BytesIO()
    doc.save(raw)
    with ZipFile(raw) as source, ZipFile(result, "w") as target:
        for name in sorted(source.namelist()):
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            target.writestr(entry, source.read(name), ZIP_DEFLATED, compresslevel=9)
    return result.getvalue()


def verify(data, restart):
    opened = Document(BytesIO(data))
    assert len(opened.sections) == 3
    assert all(section.start_type == WD_SECTION_START.NEW_PAGE for section in opened.sections)
    for index, section in enumerate(opened.sections):
        numbers = section._sectPr.find(qn("w:pgNumType"))
        if index == 1:
            assert numbers.get(qn("w:fmt")) == "lowerRoman"
            assert numbers.get(qn("w:start")) == (None if restart is None else str(restart))
        else:
            assert numbers is None
    assert tuple(p.text for p in opened.paragraphs if p.text) == (
        "Alpha first", "Alpha second", "Beta first", "Beta second", "Gamma"
    )
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    options = parser.parse_args()
    for name, restart in (("restart", 7), ("continue", None), ("overflow", 3999)):
        path = ROOT / f"physical-page-numbering-{name}.docx"
        expected = generate(restart)
        if options.generate:
            path.write_bytes(expected)
        actual = path.read_bytes()
        verify(actual, restart)
        assert actual == expected
