"""Generate and verify independent inherited font selection fixtures."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.section import WD_SECTION_START
from docx.enum.style import WD_STYLE_TYPE
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_keep_next import W, base_document, deterministic_docx

PRIMARY = "Layout Primary"
ALTERNATE = "Layout Alternate"
STYLES = "word/styles.xml"
MAIN = "word/document.xml"
FIXTURES = {
    "physical-inherited-faces.docx": (ALTERNATE, False),
    "physical-inherited-faces-alt.docx": (PRIMARY, False),
    "physical-sectioned-faces.docx": (ALTERNATE, True),
    "physical-sectioned-faces-alt.docx": (PRIMARY, True),
}


def fonts(face):
    element = OxmlElement("w:rFonts")
    element.set(qn("w:ascii"), face)
    element.set(qn("w:hAnsi"), face)
    return element


def generate(base_face, sectioned):
    doc = base_document(
        "Physical sectioned faces fixture (#45)" if sectioned else "Physical inherited faces fixture (#172)"
    )
    defaults = OxmlElement("w:docDefaults")
    run_default = OxmlElement("w:rPrDefault")
    run_properties = OxmlElement("w:rPr")
    run_properties.append(fonts(PRIMARY))
    run_default.append(run_properties)
    defaults.append(run_default)
    doc.styles.element.insert(0, defaults)
    base = doc.styles.add_style("FixtureFaceBase", WD_STYLE_TYPE.PARAGRAPH)
    base.element.get_or_add_rPr().append(fonts(base_face))
    leaf = doc.styles.add_style("FixtureFaceLeaf", WD_STYLE_TYPE.PARAGRAPH)
    leaf.base_style = base
    doc.add_paragraph("Shared word")
    if sectioned:
        second = doc.add_section(WD_SECTION_START.NEW_PAGE)
        second.page_width = Twips(2160)
        second.page_height = Twips(1600)
    doc.add_paragraph("Shared word", style=leaf)
    run = doc.add_paragraph(style=leaf).add_run("Shared word")
    run._element.get_or_add_rPr().append(fonts(ALTERNATE))
    doc.add_paragraph(style=leaf)
    return deterministic_docx(doc)


def verify(data, base_face, sectioned):
    doc = Document(BytesIO(data))
    section = doc.sections[0]
    assert len(doc.sections) == (2 if sectioned else 1)
    assert (section.page_width.twips, section.page_height.twips) == (1600, 1250)
    assert all(m.twips == 200 for m in (
        section.left_margin, section.right_margin, section.top_margin, section.bottom_margin
    ))
    assert section.gutter.twips == 0
    assert doc.styles["Normal"].font.size.pt == 12
    paragraphs = list(doc.paragraphs)
    if sectioned:
        boundary = paragraphs.pop(1)
        assert boundary.text == "" and not boundary.runs and boundary.style.style_id == "Normal"
        assert doc.sections[1].start_type == WD_SECTION_START.NEW_PAGE
        assert (doc.sections[1].page_width.twips, doc.sections[1].page_height.twips) == (2160, 1600)
    assert [p.text for p in paragraphs] == ["Shared word"] * 3 + [""]
    assert [p.style.style_id for p in paragraphs] == ["Normal"] + ["FixtureFaceLeaf"] * 3
    assert doc.styles["FixtureFaceLeaf"].base_style.style_id == "FixtureFaceBase"
    assert doc.styles["FixtureFaceBase"].font.name == base_face
    assert [p.runs[0].font.name for p in paragraphs[:3]] == [None, None, ALTERNATE]
    assert not paragraphs[3].runs
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read(MAIN)).find(f"{W}body")
        styles = ET.fromstring(package.read(STYLES))
    defaults = styles.find(f"{W}docDefaults")
    assert [e.tag for e in defaults] == [f"{W}rPrDefault"]
    default_run = defaults[0][0]
    assert defaults[0].tag == f"{W}rPrDefault" and default_run.tag == f"{W}rPr"
    assert [(e.tag, e.attrib) for e in default_run] == [
        (f"{W}rFonts", {f"{W}ascii": PRIMARY, f"{W}hAnsi": PRIMARY})
    ]
    normal = styles.find(f"{W}style[@{W}styleId='Normal']")
    assert normal.get(f"{W}default") == "1"
    assert normal.find(f"{W}basedOn") is None and normal.find(f"{W}pPr") is None
    assert [(e.tag, e.attrib) for e in normal.find(f"{W}rPr")] == [
        (f"{W}sz", {f"{W}val": "24"})
    ]
    base = styles.find(f"{W}style[@{W}styleId='FixtureFaceBase']")
    leaf = styles.find(f"{W}style[@{W}styleId='FixtureFaceLeaf']")
    assert [e.tag for e in base] == [f"{W}name", f"{W}rPr"]
    assert [(e.tag, e.attrib) for e in base.find(f"{W}rPr")] == [
        (f"{W}rFonts", {f"{W}ascii": base_face, f"{W}hAnsi": base_face})
    ]
    assert [e.tag for e in leaf] == [f"{W}name", f"{W}basedOn"]
    assert leaf[1].get(f"{W}val") == "FixtureFaceBase"
    paragraphs = list(body)[:-1]
    assert [e.tag for e in paragraphs] == [f"{W}p"] * (5 if sectioned else 4)
    assert body[-1].tag == f"{W}sectPr"
    if sectioned:
        [boundary_props] = paragraphs.pop(1)
        assert boundary_props.tag == f"{W}pPr"
        assert [e.tag for e in boundary_props] == [f"{W}sectPr"]
    for index, paragraph in enumerate(paragraphs):
        expected = ([f"{W}pPr"] if index else []) + ([f"{W}r"] if index < 3 else [])
        assert [e.tag for e in paragraph] == expected
        if index:
            assert [(e.tag, e.attrib) for e in paragraph[0]] == [
                (f"{W}pStyle", {f"{W}val": "FixtureFaceLeaf"})
            ]
        if index < 3:
            run = paragraph[-1]
            assert [e.tag for e in run] == ([f"{W}rPr"] if index == 2 else []) + [f"{W}t"]
            assert run[-1].text == "Shared word"
            if index == 2:
                assert [(e.tag, e.attrib) for e in run[0]] == [
                    (f"{W}rFonts", {f"{W}ascii": ALTERNATE, f"{W}hAnsi": ALTERNATE})
                ]


def verify_style_only(original, alternate):
    with ZipFile(BytesIO(original)) as left, ZipFile(BytesIO(alternate)) as right:
        assert left.namelist() == right.namelist()
        for name in left.namelist():
            expected = left.read(name)
            if name == STYLES:
                old = b'<w:rFonts w:ascii="Layout Alternate" w:hAnsi="Layout Alternate"/>'
                new = b'<w:rFonts w:ascii="Layout Primary" w:hAnsi="Layout Primary"/>'
                assert expected.count(old) == 1
                expected = expected.replace(old, new)
            assert expected == right.read(name), name


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    generated = {name: generate(*args) for name, args in FIXTURES.items()}
    for name, data in generated.items():
        verify(data, *FIXTURES[name])
        assert data == generate(*FIXTURES[name]), name
    verify_style_only(generated["physical-inherited-faces.docx"], generated["physical-inherited-faces-alt.docx"])
    verify_style_only(generated["physical-sectioned-faces.docx"], generated["physical-sectioned-faces-alt.docx"])
    for name, data in generated.items():
        fixture = Path(__file__).with_name(name)
        if args.generate:
            fixture.write_bytes(data)
        elif data != fixture.read_bytes():
            parser.exit(1, f"{name}: bytes differ from independent regeneration\n")
    print("Fixtures OK: deterministic ZIPs, inherited faces, direct override and one style difference")
