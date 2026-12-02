"""Generate the independent sectioned inherited-spacing fixture pair."""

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

from generate_keep_next import W, base_document, deterministic_docx


def generate(control):
    doc = base_document("Inherited body spacing (#44)")
    section = doc.sections[0]
    section.page_height = Twips(3400)
    section.page_width = Twips(2800)
    # Disable the stock line grid explicitly.
    section._sectPr.find(qn("w:docGrid")).set(qn("w:type"), "default")
    styles = doc.styles
    defaults = OxmlElement("w:docDefaults")
    paragraph_default = OxmlElement("w:pPrDefault")
    properties = OxmlElement("w:pPr")
    spacing = OxmlElement("w:spacing")
    spacing.set(qn("w:after"), str(0 if control else 200))
    spacing.set(qn("w:line"), str(240 if control else 276))
    spacing.set(qn("w:lineRule"), "auto")
    properties.append(spacing)
    paragraph_default.append(properties)
    defaults.append(paragraph_default)
    styles.element.insert(0, defaults)

    styles["Normal"].paragraph_format.space_before = Twips(0 if control else 100)
    base = styles.add_style("SpacingBase", WD_STYLE_TYPE.PARAGRAPH)
    base.paragraph_format.space_after = Twips(0 if control else 220)
    middle = styles.add_style("SpacingMiddle", WD_STYLE_TYPE.PARAGRAPH)
    middle.base_style = base
    middle.paragraph_format.space_before = Twips(0 if control else 250)
    leaf = styles.add_style("SpacingLeaf", WD_STYLE_TYPE.PARAGRAPH)
    leaf.base_style = middle
    leaf.paragraph_format.line_spacing = 1.0 if control else 1.25
    detached = styles.add_style("SpacingDetached", WD_STYLE_TYPE.PARAGRAPH)

    doc.add_paragraph("A😀\nBeta")
    doc.add_paragraph("Gamma\nDelta", leaf)
    reset = doc.add_paragraph("Reset\nAgain", leaf)
    reset.paragraph_format.space_before = Twips(0)
    reset.paragraph_format.space_after = Twips(0)
    reset.paragraph_format.line_spacing = 1.0
    doc.add_paragraph("Detached\nStyle", detached)
    doc.add_paragraph("Nearby edit")
    doc.add_section()
    doc.add_paragraph("Second section")
    return deterministic_docx(doc)


def verify(source, control, preview=None):
    with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(control)) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [
            "word/styles.xml"
        ]
        root = ET.fromstring(a.read("word/styles.xml"))
        assert root.find(f"{W}docDefaults/{W}pPrDefault/{W}pPr/{W}spacing").attrib == {
            f"{W}after": "200", f"{W}line": "276", f"{W}lineRule": "auto"
        }
    doc = Document(BytesIO(source))
    assert len(doc.sections) == 2
    assert doc.styles["Normal"].paragraph_format.space_before.twips == 100
    assert doc.styles["SpacingLeaf"].base_style.base_style.name == "SpacingBase"
    assert doc.styles["SpacingLeaf"].paragraph_format.line_spacing == 1.25
    assert doc.styles["SpacingDetached"].base_style is None
    assert doc.paragraphs[1].paragraph_format.line_spacing is None
    assert doc.paragraphs[2].paragraph_format.space_after.twips == 0
    assert doc.paragraphs[2].paragraph_format.line_spacing == 1.0
    if preview:
        edited = Document(preview)
        expected = [p.text for p in doc.paragraphs]
        expected[4] = "Nearby! edit"
        assert [p.text for p in edited.paragraphs] == expected
        with ZipFile(BytesIO(source)) as a, ZipFile(preview) as b:
            assert sorted(a.namelist()) == sorted(b.namelist())
            assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [
                "word/document.xml"
            ]
            main = "word/document.xml"
            assert ET.tostring(ET.fromstring(a.read(main))) == ET.tostring(
                ET.fromstring(b.read(main).replace(b"Nearby! edit", b"Nearby edit"))
            )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    parser.add_argument("--preview", type=Path)
    args = parser.parse_args()
    source, control = generate(False), generate(True)
    verify(source, control, args.preview)
    for name, data in [("inherited", source), ("control", control)]:
        path = Path(__file__).with_name(f"physical-inherited-spacing-{name}.docx")
        if args.generate:
            path.write_bytes(data)
        else:
            assert path.read_bytes() == data, f"{path.name} differs from independent regeneration"
    print("Fixture pair verified: styles-only change, reproducible DOCX bytes")
