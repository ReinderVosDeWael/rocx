"""Generate and verify independent direct font selection fixtures."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_keep_next import W, base_document, deterministic_docx

PRIMARY = "Layout Primary"
ALTERNATE = "Layout Alternate"
TEXT = ("Shared word", "Shared word", "Shared word")
MAIN = "word/document.xml"
FIXTURES = {
    "physical-direct-faces.docx": PRIMARY,
    "physical-direct-faces-alt.docx": ALTERNATE,
}


def generate(second_face):
    doc = base_document("Physical direct faces fixture (#159)")
    for text, face in zip(TEXT, (None, second_face, ALTERNATE), strict=True):
        run = doc.add_paragraph().add_run(text)
        if face is not None:
            fonts = OxmlElement("w:rFonts")
            fonts.set(qn("w:ascii"), face)
            fonts.set(qn("w:hAnsi"), face)
            run._element.get_or_add_rPr().append(fonts)
    return deterministic_docx(doc)


def verify(data, second_face):
    doc = Document(BytesIO(data))
    assert len(doc.sections) == 1
    section = doc.sections[0]
    assert (section.page_width.twips, section.page_height.twips) == (1600, 1250)
    assert all(m.twips == 200 for m in (
        section.left_margin, section.right_margin, section.top_margin, section.bottom_margin
    ))
    assert section.gutter.twips == 0
    assert doc.styles["Normal"].font.size.pt == 12
    assert tuple(p.text for p in doc.paragraphs) == TEXT
    assert [p.runs[0].font.name for p in doc.paragraphs] == [None, second_face, ALTERNATE]
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read(MAIN)).find(f"{W}body")
        styles = ET.fromstring(package.read("word/styles.xml"))
    assert styles.find(f"{W}docDefaults") is None
    normal = styles.find(f"{W}style[@{W}styleId='Normal']")
    assert normal.get(f"{W}default") == "1"
    assert normal.find(f"{W}basedOn") is None
    assert normal.find(f"{W}pPr") is None
    assert [(p.tag, p.attrib) for p in normal.find(f"{W}rPr")] == [
        (f"{W}sz", {f"{W}val": "24"})
    ]
    assert [child.tag for child in body] == [f"{W}p"] * 3 + [f"{W}sectPr"]
    for paragraph, text, face in zip(body[:3], TEXT, (None, second_face, ALTERNATE), strict=True):
        assert [child.tag for child in paragraph] == [f"{W}r"]
        run = paragraph[0]
        assert [child.tag for child in run] == ([f"{W}rPr"] if face else []) + [f"{W}t"]
        if face:
            assert [(p.tag, p.attrib) for p in run[0]] == [
                (f"{W}rFonts", {f"{W}ascii": face, f"{W}hAnsi": face})
            ]
        assert run[-1].text == text


def verify_font_only(original, alternate):
    with ZipFile(BytesIO(original)) as left, ZipFile(BytesIO(alternate)) as right:
        assert left.namelist() == right.namelist()
        for name in left.namelist():
            expected = left.read(name)
            if name == MAIN:
                old = b'<w:rFonts w:ascii="Layout Primary" w:hAnsi="Layout Primary"/>'
                new = b'<w:rFonts w:ascii="Layout Alternate" w:hAnsi="Layout Alternate"/>'
                assert expected.count(old) == 1
                expected = expected.replace(old, new)
            assert expected == right.read(name), name


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    generated = {name: generate(face) for name, face in FIXTURES.items()}
    for name, data in generated.items():
        verify(data, FIXTURES[name])
    verify_font_only(*generated.values())
    for name, data in generated.items():
        fixture = Path(__file__).with_name(name)
        if args.generate:
            fixture.write_bytes(data)
        elif data != fixture.read_bytes():
            parser.exit(1, f"{name}: bytes differ from independent regeneration\n")
    print("Fixtures OK: reproducible ZIPs, direct faces, identical text and one declaration difference")
