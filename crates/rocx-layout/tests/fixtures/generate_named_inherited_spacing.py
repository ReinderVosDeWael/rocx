"""Generate named face spacing and guarded margin-story controls with python-docx."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.style import WD_STYLE_TYPE
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

VARIANTS = ("control", "inherited", "story-default", "story-style")


def generate(variant):
    from generate_direct_faces import ALTERNATE, PRIMARY
    from generate_keep_next import base_document, deterministic_docx

    control = variant == "control"
    doc = base_document("Named body spacing with primary-face margin stories")
    section = doc.sections[0]
    section.page_width = Twips(2800)
    section.page_height = Twips(2200)
    section.top_margin = section.bottom_margin = Twips(400)
    section.header_distance = section.footer_distance = Twips(60)
    section._sectPr.find(qn("w:docGrid")).set(qn("w:type"), "default")
    doc.styles["Normal"].font.name = PRIMARY
    base = doc.styles.add_style("BodySpacing", WD_STYLE_TYPE.PARAGRAPH)
    base.paragraph_format.space_before = Twips(0 if control else 100)
    base.paragraph_format.space_after = Twips(0 if control else 200)
    base.paragraph_format.line_spacing = 1.0 if control else 1.15
    leaf = doc.styles.add_style("LeafSpacing", WD_STYLE_TYPE.PARAGRAPH)
    leaf.base_style = base
    leaf.font.name = ALTERNATE
    leaf.paragraph_format.space_before = Twips(0 if control else 250)
    leaf.paragraph_format.line_spacing = 1.0 if control else 1.25

    for story, text in (
        (section.header, "Header"),
        (section.footer, "Footer"),
        (section.first_page_footer, "Dormant"),
    ):
        p = story.paragraphs[0]
        p._p.remove(p._p.pPr)
        p.add_run(text)
    if variant == "story-style":
        # An active inherited after-gap in a story which is never selected.
        style = doc.styles.add_style("StoryGap", WD_STYLE_TYPE.PARAGRAPH)
        style.base_style = doc.styles["Normal"]
        style.paragraph_format.space_after = Twips(20)
        section.first_page_footer.paragraphs[0].style = style
    if variant == "story-default":
        defaults = OxmlElement("w:docDefaults")
        default_paragraph = OxmlElement("w:pPrDefault")
        properties = OxmlElement("w:pPr")
        spacing = OxmlElement("w:spacing")
        spacing.set(qn("w:after"), "20")
        properties.append(spacing)
        default_paragraph.append(properties)
        defaults.append(default_paragraph)
        doc.styles.element.insert(0, defaults)

    doc.add_paragraph("Alpha\nBeta", base)
    alternate = doc.add_paragraph("Alpha\nBeta", leaf)
    alternate.runs[0].font.name = ALTERNATE
    doc.add_section()
    empty = doc.add_paragraph(style=leaf)
    empty.paragraph_format.space_before = Twips(0)
    empty.paragraph_format.space_after = Twips(0)
    empty.paragraph_format.line_spacing = 1.0
    doc.add_paragraph("Nearby", base)
    return deterministic_docx(doc)


def verify(data, control, preview=None):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Alpha\nBeta", "Alpha\nBeta", "", "", "Nearby"]
    assert doc.paragraphs[1].style.base_style.style_id == "BodySpacing"
    assert doc.paragraphs[1].style.paragraph_format.line_spacing == 1.25
    assert doc.paragraphs[3].paragraph_format.line_spacing == 1.0
    first, last = doc.sections
    assert doc.paragraphs[0].style.paragraph_format.line_spacing == 1.15
    assert first.header.paragraphs[0].text == "Header"
    assert first.footer.paragraphs[0].text == "Footer"
    assert first.first_page_footer.paragraphs[0].text == "Dormant"
    assert not first.different_first_page_header_footer
    assert last.header.is_linked_to_previous
    assert last.footer.is_linked_to_previous
    with ZipFile(BytesIO(data)) as a, ZipFile(BytesIO(control)) as b:
        assert a.namelist() == b.namelist()
        assert {part for part in a.namelist() if a.read(part) != b.read(part)} == {
            "word/styles.xml"
        }
    if preview:
        edited = Document(BytesIO(preview))
        assert [p.text for p in edited.paragraphs] == ["Alpha\nBeta", "Alpha\nBeta", "", "", "Ne!arby"]
        with ZipFile(BytesIO(data)) as a, ZipFile(BytesIO(preview)) as b:
            assert a.namelist() == b.namelist()
            assert {part for part in a.namelist() if a.read(part) != b.read(part)} == {
                "word/document.xml"
            }
            main = "word/document.xml"
            assert ET.tostring(ET.fromstring(a.read(main))) == ET.tostring(
                ET.fromstring(b.read(main).replace(b"Ne!arby", b"Nearby"))
            )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    parser.add_argument("--preview", type=Path)
    args = parser.parse_args()
    cases = {name: generate(name) for name in VARIANTS}
    verify(cases["inherited"], cases["control"], args.preview.read_bytes() if args.preview else None)
    for name, data in cases.items():
        path = Path(__file__).with_name(f"physical-named-inherited-spacing-{name}.docx")
        if args.generate:
            path.write_bytes(data)
        else:
            assert path.read_bytes() == data, f"{path.name} differs from independent regeneration"
    print("Named spacing fixtures match independent python-docx generation and readback")
