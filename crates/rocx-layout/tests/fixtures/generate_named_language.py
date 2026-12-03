"""Generate independent DOCX inputs and a synthetic English locl witness face."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.enum.style import WD_STYLE_TYPE
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Inches
from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

from generate_keep_next import deterministic_docx


TEXT = "AAA AAA AAA"
TUPLE = {"val": "en-US", "eastAsia": "en-US", "bidi": "ar-SA"}
VARIANTS = ("control", "defaults", "style", "dormant-language", "dormant-script", "hyphenation")
FIXTURES = Path(__file__).resolve().parent


def child(parent, name, **attrs):
    node = OxmlElement(f"w:{name}")
    for key, value in attrs.items():
        node.set(qn(f"w:{key}"), value)
    parent.append(node)
    return node


def generate(variant):
    doc = Document()
    doc.core_properties.title = "Named inherited language — synthetic locl witness"
    doc.settings.element.find(qn("w:zoom")).set(qn("w:percent"), "100")
    section = doc.sections[0]
    section.page_width = Inches(3)
    section.page_height = Inches(3)
    section.left_margin = section.right_margin = Inches(1)
    section.top_margin = section.bottom_margin = Inches(1)
    section.header_distance = section.footer_distance = Inches(0.25)
    section.header.paragraphs[0].text = TEXT
    section.first_page_footer.paragraphs[0].text = "A"
    assert not section.different_first_page_header_footer
    doc.add_paragraph(TEXT)
    doc.add_paragraph()
    doc.add_paragraph("A\nA")
    styles = doc.styles
    defaults = styles.element.find(qn("w:docDefaults"))
    defaults.clear()
    default_run = child(child(defaults, "rPrDefault"), "rPr")
    child(default_run, "sz", val="24")
    normal = styles["Normal"]
    for style in list(styles):
        if style.style_id not in ("Normal", "DefaultParagraphFont"):
            styles.element.remove(style.element)
    leaf = styles.add_style("StoryLeaf", WD_STYLE_TYPE.PARAGRAPH)
    leaf.base_style = normal
    doc.paragraphs[0].style = leaf
    section.header.paragraphs[0].style = leaf
    footer = section.first_page_footer.paragraphs[0]
    footer.style = leaf

    if variant in ("defaults", "dormant-language", "hyphenation"):
        child(default_run, "lang", **TUPLE)
    elif variant in ("style", "dormant-script"):
        child(normal.element.get_or_add_rPr(), "lang", **TUPLE)
    if variant == "dormant-script":
        footer.runs[0].text = "א"
    elif variant == "dormant-language":
        dormant = styles.add_style("Dormant", WD_STYLE_TYPE.PARAGRAPH)
        dormant.base_style = leaf
        footer.style = dormant
        child(dormant.element.get_or_add_rPr(), "lang", **{**TUPLE, "val": "tr-TR"})
    elif variant == "hyphenation":
        doc.settings.element.insert_element_before(
            OxmlElement("w:autoHyphenation"), "w:characterSpacingControl",
        )
    return deterministic_docx(doc)


def font():
    # Entirely synthetic face: no copied outlines or metric data.
    widths = {".notdef": 500, "space": 250, "A": 500, "A.eng": 1000, "exclam": 300}
    builder = FontBuilder(1000, isTTF=True)
    builder.font.recalcTimestamp = False
    builder.font["head"].created = builder.font["head"].modified = 2082844800
    builder.setupGlyphOrder(list(widths))
    builder.setupCharacterMap({32: "space", 33: "exclam", 65: "A"})
    glyphs = {}
    for name, width in widths.items():
        pen = TTGlyphPen(None)
        if name not in (".notdef", "space"):
            pen.moveTo((20, 0))
            pen.lineTo((width - 20, 0))
            pen.lineTo((width // 2, 650))
            pen.closePath()
        glyphs[name] = pen.glyph()
    builder.setupGlyf(glyphs)
    builder.setupHorizontalMetrics({name: (width, 0 if name in (".notdef", "space") else 20)
                                    for name, width in widths.items()})
    builder.setupHorizontalHeader(ascent=800, descent=-200)
    builder.setupNameTable({
        "familyName": "Layout English Witness",
        "styleName": "Regular",
        "uniqueFontIdentifier": "LayoutEnglishWitness-1",
        "fullName": "Layout English Witness",
        "psName": "LayoutEnglishWitness",
    })
    builder.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
    builder.setupPost()
    addOpenTypeFeaturesFromString(builder.font, """
        languagesystem latn dflt;
        languagesystem latn ENG;
        feature locl {
            script latn;
            language ENG exclude_dflt;
            sub A by A.eng;
        } locl;
    """)
    output = BytesIO()
    builder.save(output)
    return output.getvalue()


def verify(data, variant, control):
    doc = Document(BytesIO(data))
    (section,) = doc.sections
    assert not section.different_first_page_header_footer
    assert [p.text for p in doc.paragraphs] == [TEXT, "", "A\nA"]
    assert doc.paragraphs[0].style.base_style.style_id == "Normal"
    assert section.header.paragraphs[0].text == TEXT
    assert section.first_page_footer.paragraphs[0].text == (
        "א" if variant == "dormant-script" else "A"
    )
    if variant in ("defaults", "style"):
        with ZipFile(BytesIO(data)) as actual, ZipFile(BytesIO(control)) as expected:
            assert actual.namelist() == expected.namelist()
            assert [part for part in actual.namelist() if actual.read(part) != expected.read(part)] == [
                "word/styles.xml"
            ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()

    def check(path, data):
        if args.generate:
            path.write_bytes(data)
        else:
            assert path.read_bytes() == data, path

    check(FIXTURES.parent / "fonts" / "EnglishWitness.ttf", font())
    control = generate("control")
    for variant in VARIANTS:
        data = generate(variant)
        verify(data, variant, control)
        check(FIXTURES / f"physical-named-language-{variant}.docx", data)
    print("Synthetic face and named-language fixtures match generation and independent DOCX readback")


if __name__ == "__main__":
    main()
