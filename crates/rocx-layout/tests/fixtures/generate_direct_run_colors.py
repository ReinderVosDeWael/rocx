"""Generate and verify the independent direct run color fixtures."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.shared import RGBColor

from generate_keep_next import W, base_document, deterministic_docx

FIXTURES = {
    "physical-direct-run-colors.docx": ("C02030", "2050B0"),
    "physical-direct-run-colors-alternate.docx": ("A03050", "3070C0"),
}
RUN_TEXT = (("Alpha ", "Delta", " tail"), ("After",))
MAIN = "word/document.xml"
SPACE = "{http://www.w3.org/XML/1998/namespace}space"


def generate(colors):
    doc = base_document("Physical direct run colors fixture (#125)")
    for texts, run_colors in zip(RUN_TEXT, ((*colors, None), (None,)), strict=True):
        paragraph = doc.add_paragraph()
        for text, color in zip(texts, run_colors, strict=True):
            run = paragraph.add_run(text)
            if color is not None:
                run.font.color.rgb = RGBColor.from_string(color)
    return deterministic_docx(doc)


def verify(data, colors):
    doc = Document(BytesIO(data))
    assert len(doc.sections) == 1
    section = doc.sections[0]
    assert (section.page_width.twips, section.page_height.twips) == (1600, 1250)
    margins = (section.left_margin, section.right_margin, section.top_margin, section.bottom_margin)
    assert all(margin.twips == 200 for margin in margins)
    assert section.gutter.twips == 0
    assert doc.styles["Normal"].font.size.pt == 12
    assert [p.text for p in doc.paragraphs] == ["Alpha Delta tail", "After"]
    assert [tuple(run.text for run in p.runs) for p in doc.paragraphs] == list(RUN_TEXT)
    expected_rgb = [RGBColor.from_string(color) for color in colors] + [None, None]
    assert [run.font.color.rgb for p in doc.paragraphs for run in p.runs] == expected_rgb

    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read(MAIN)).find(f"{W}body")
        styles = ET.fromstring(package.read("word/styles.xml"))
    assert styles.find(f"{W}docDefaults") is None
    normal = styles.find(f"{W}style[@{W}styleId='Normal']")
    assert normal.get(f"{W}default") == "1"
    assert normal.find(f"{W}basedOn") is None
    assert normal.find(f"{W}pPr") is None
    normal_props = normal.find(f"{W}rPr")
    assert [(child.tag, child.attrib) for child in normal_props] == [(f"{W}sz", {f"{W}val": "24"})]
    assert [child.tag for child in body] == [f"{W}p", f"{W}p", f"{W}sectPr"]
    expected_colors = ((*colors, None), (None,))
    for paragraph, texts, run_colors in zip(body[:2], RUN_TEXT, expected_colors, strict=True):
        assert [child.tag for child in paragraph] == [f"{W}r"] * len(texts)
        for run, text, color in zip(paragraph, texts, run_colors, strict=True):
            assert [child.tag for child in run] == ([f"{W}rPr"] if color else []) + [f"{W}t"]
            if color:
                assert [(child.tag, child.attrib) for child in run[0]] == [
                    (f"{W}color", {f"{W}val": color}),
                ]
            assert run[-1].text == text
            assert run[-1].attrib == ({SPACE: "preserve"} if text != text.strip() else {})


def verify_color_only(original, alternate, original_colors, alternate_colors):
    with ZipFile(BytesIO(original)) as left, ZipFile(BytesIO(alternate)) as right:
        assert left.namelist() == right.namelist()
        for name in left.namelist():
            expected = left.read(name)
            if name == MAIN:
                for before, after in zip(original_colors, alternate_colors, strict=True):
                    old = f'<w:color w:val="{before}"/>'.encode()
                    new = f'<w:color w:val="{after}"/>'.encode()
                    assert expected.count(old) == 1
                    expected = expected.replace(old, new)
            assert expected == right.read(name), name


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    generated = {name: generate(colors) for name, colors in FIXTURES.items()}
    for name, data in generated.items():
        verify(data, FIXTURES[name])
    verify_color_only(*generated.values(), *FIXTURES.values())
    for name, data in generated.items():
        fixture = Path(__file__).with_name(name)
        if args.generate:
            fixture.write_bytes(data)
        elif data != fixture.read_bytes():
            parser.exit(1, f"{name}: bytes differ from independent regeneration\n")
    print("Fixtures OK: reproducible ZIPs, direct RGB only, identical text and run boundaries")
