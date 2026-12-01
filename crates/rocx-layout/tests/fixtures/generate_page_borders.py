"""Generate and independently verify direct page-border DOCX fixtures."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.enum.section import WD_SECTION_START
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt

from generate_keep_next import base_document, deterministic_docx

HERE = Path(__file__).parent
BASENAME = "physical-page-borders"
FIRST = (
    ("top", "single", "12", "6", "203060"),
    ("left", "dashed", "8", "4", "606060"),
    ("bottom", "single", "12", "6", "203060"),
    ("right", "dashed", "8", "4", "606060"),
)
SECOND = (("top", "single", "4", "3", "884422"), ("left", "dashed", "8", "2", "004488"))


def set_borders(section, settings, edges):
    group = OxmlElement("w:pgBorders")
    for key, value in settings.items():
        group.set(qn(f"w:{key}"), value)
    for side, style, size, space, color in edges:
        edge = OxmlElement(f"w:{side}")
        for key, value in zip(("val", "sz", "space", "color"), (style, size, space, color)):
            edge.set(qn(f"w:{key}"), value)
        group.append(edge)
    section._sectPr.insert_element_before(group, "w:cols", "w:docGrid")


def generate(variant):
    doc = base_document("Physical page borders (#47)")
    for i in range(3):
        p = doc.add_paragraph(("First", "Second", "Third")[i])
        if i > 0:
            p.paragraph_format.page_break_before = True
    doc.add_section(WD_SECTION_START.ODD_PAGE)
    doc.add_paragraph("New section")
    doc.add_paragraph("Last").paragraph_format.page_break_before = True
    for section, (width, height) in zip(doc.sections, ((180, 100), (190, 105))):
        section.page_width, section.page_height = Pt(width), Pt(height)
        section.left_margin, section.right_margin = Pt(21), Pt(25)
        section.top_margin, section.bottom_margin = Pt(20), Pt(24)
        section.header_distance = Pt(3)
    if variant != "-plain":
        first, second = doc.sections
        sides = FIRST
        if variant == "-art":
            sides = (("top", "apples", "12", "6", "203060"), *FIRST[1:])
        set_borders(first, {"offsetFrom": "page", "display": "firstPage", "zOrder": "back"}, sides)
        # Exercise the default text reference and front paint.
        set_borders(second, {"display": "notFirstPage"}, SECOND)
        if variant == "-header":
            header = first.header
            styled = header.paragraphs[0]._p
            header.add_paragraph("Header")
            styled.getparent().remove(styled)
    return deterministic_docx(doc)


def verify(data, variant):
    with ZipFile(BytesIO(data)) as source:
        assert source.testzip() is None
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["First", "Second", "Third", "", "New section", "Last"]
    first, second = doc.sections
    assert second.start_type == WD_SECTION_START.ODD_PAGE
    assert [(s.page_width.pt, s.page_height.pt) for s in doc.sections] == [(180, 100), (190, 105)]
    groups = [s._sectPr.find(qn("w:pgBorders")) for s in (first, second)]
    if variant == "-plain":
        assert groups == [None, None]
    else:
        assert dict(groups[0].attrib) == {
            qn("w:offsetFrom"): "page", qn("w:display"): "firstPage", qn("w:zOrder"): "back",
        }
        assert [edge.tag.rsplit("}", 1)[1] for edge in groups[0]] == [side for side, *_ in FIRST]
        assert groups[0][0].get(qn("w:val")) == ("apples" if variant == "-art" else "single")
        assert dict(groups[1].attrib) == {qn("w:display"): "notFirstPage"}
    if variant == "-header":
        assert not first.header.is_linked_to_previous
        assert second.header.is_linked_to_previous
        assert second.header.paragraphs[0].text == "Header"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for variant in ("", "-plain", "-art", "-header"):
        path = HERE / f"{BASENAME}{variant}.docx"
        data = generate(variant)
        verify(data, variant)
        if args.generate:
            path.write_bytes(data)
        else:
            assert path.read_bytes() == data, path
    print("Fixture OK: direct page borders, borderless control, art edge and inherited story")
