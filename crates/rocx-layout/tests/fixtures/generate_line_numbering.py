"""Build independent NextPage line-numbering witnesses for layout."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.enum.section import WD_SECTION_START
from docx.enum.text import WD_LINE_SPACING
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt

ROOT = Path(__file__).parent
MODES = ("newPage", "newSection", "continuous")


def generate(mode, later_start):
    doc = Document()
    for rel in list(doc.part.rels.values()):
        if rel.reltype.rsplit("/", 1)[-1] in {"settings", "stylesWithEffects"}:
            doc.part.drop_rel(rel.rId)
    defaults = doc.styles.element.find(qn("w:docDefaults"))
    defaults.getparent().remove(defaults)
    doc.styles["Normal"].font.size = Pt(12)
    section = doc.sections[0]
    section.page_width, section.page_height = Pt(340), Pt(240)
    section.left_margin = section.right_margin = Pt(32)
    section.top_margin = section.bottom_margin = Pt(32)
    section.start_type = WD_SECTION_START.NEW_PAGE
    section._sectPr.remove(section._sectPr.find(qn("w:docGrid")))
    for part, start in (("A", 0), ("B", later_start)):
        if part == "B":
            section = doc.add_section(WD_SECTION_START.NEW_PAGE)
        props = section._sectPr
        old = props.find(qn("w:lnNumType"))
        if old is not None:
            props.remove(old)
        if mode is not None:
            line_numbering = OxmlElement("w:lnNumType")
            for key, value in attributes(mode, start).items():
                line_numbering.set(qn(f"w:{key}"), value)
            props.insert_element_before(line_numbering, "w:cols")
        for number in range(1, 9):
            paragraph = doc.add_paragraph(f"{part}{number}")
            paragraph.paragraph_format.space_after = Pt(0)
            paragraph.paragraph_format.line_spacing = Pt(17)
            paragraph.paragraph_format.line_spacing_rule = WD_LINE_SPACING.AT_LEAST
            if number == 2 and mode is not None:
                paragraph._p.get_or_add_pPr().insert_element_before(
                    OxmlElement("w:suppressLineNumbers"), "w:spacing"
                )
            if number == 5:
                paragraph.paragraph_format.page_break_before = True

    raw, result = BytesIO(), BytesIO()
    doc.save(raw)
    with ZipFile(raw) as source, ZipFile(result, "w") as target:
        for name in sorted(source.namelist()):
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            target.writestr(entry, source.read(name), ZIP_DEFLATED, compresslevel=9)
    return result.getvalue()


def attributes(mode, start):
    return {"countBy": "2", "distance": "240", "start": str(start), "restart": mode}


def verify(data, mode, later_start):
    doc = Document(BytesIO(data))
    assert len(doc.sections) == 2
    for section, start in zip(doc.sections, (0, later_start), strict=True):
        assert section.start_type == WD_SECTION_START.NEW_PAGE
        assert section.left_margin.pt == 32
        node = section._sectPr.find(qn("w:lnNumType"))
        if mode is None:
            assert node is None
        else:
            assert node.attrib == {
                qn(f"w:{key}"): value for key, value in attributes(mode, start).items()
            }
    paragraphs = {p.text: p for p in doc.paragraphs if p.text}
    assert tuple(paragraphs) == tuple(f"{part}{n}" for part in "AB" for n in range(1, 9))
    assert all(p.paragraph_format.line_spacing_rule == WD_LINE_SPACING.AT_LEAST
               for p in paragraphs.values())
    assert sorted(p.text for p in paragraphs.values() if p.paragraph_format.page_break_before) == [
        "A5", "B5"
    ]
    assert sorted(
        p.text for p in paragraphs.values() if p._p.find(".//" + qn("w:suppressLineNumbers")) is not None
    ) == ([] if mode is None else ["A2", "B2"])
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    options = parser.parse_args()
    configs = [("control", None, 0)] + [
        (f"{mode}-{start}", mode, start) for mode in MODES for start in (0, 17)
    ]
    for suffix, mode, start in configs:
        path = ROOT / f"physical-line-numbering-{suffix}.docx"
        expected = generate(mode, start)
        if options.generate:
            path.write_bytes(expected)
        actual = path.read_bytes()
        verify(actual, mode, start)
        assert actual == expected


if __name__ == "__main__":
    main()
