"""Generate and independently verify the #102 paragraph page-break fixture."""

import argparse
from datetime import datetime, timezone
from fractions import Fraction
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Pt, Twips

FIXTURE = Path(__file__).with_name("physical-page-breaks.docx")
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
PAGE = (
    ("page_width", "pgSz", "w", 1600),
    ("page_height", "pgSz", "h", 1680),
    ("left_margin", "pgMar", "left", 200),
    ("right_margin", "pgMar", "right", 200),
    ("top_margin", "pgMar", "top", 200),
    ("bottom_margin", "pgMar", "bottom", 200),
    ("header_distance", "pgMar", "header", 100),
    ("footer_distance", "pgMar", "footer", 100),
    ("gutter", "pgMar", "gutter", 0),
)
PARAGRAPHS = (("First", True), ("Stay", False), ("Next", True), ("Last", None))


def generate():
    doc = Document()
    doc.core_properties.title = "Physical paragraph page-break fixture (#102)"
    stamp = datetime(2000, 1, 1, tzinfo=timezone.utc)
    doc.core_properties.created = doc.core_properties.modified = stamp
    section = doc.sections[0]
    for property_name, _, _, value in PAGE:
        setattr(section, property_name, Twips(value))

    # Leave paragraphs and runs plain except for the direct breaks. Remove
    # template document defaults (font, language and spacing); set only size.
    defaults = doc.styles.element.find(qn("w:docDefaults"))
    defaults.getparent().remove(defaults)
    doc.styles["Normal"].font.size = Pt(12)
    for text, flag in PARAGRAPHS:
        paragraph = doc.add_paragraph(text)
        if flag is not None:
            paragraph.paragraph_format.page_break_before = flag

    raw = BytesIO()
    doc.save(raw)
    result = BytesIO()
    with ZipFile(raw) as source, ZipFile(result, "w") as target:
        for name in sorted(source.namelist()):
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            target.writestr(entry, source.read(name), ZIP_DEFLATED, compresslevel=9)
    return result.getvalue()


def verify(data):
    def check(actual, expected, label):
        if actual != expected:
            raise ValueError(f"{label}: expected {expected!r}, got {actual!r}")

    doc = Document(BytesIO(data))
    check(len(doc.sections), 1, "section count")
    section = doc.sections[0]
    for property_name, _, _, value in PAGE:
        check(getattr(section, property_name).twips, value, property_name)
    check(
        tuple((p.text, p.paragraph_format.page_break_before) for p in doc.paragraphs),
        PARAGRAPHS,
        "paragraph text and direct flags",
    )
    check(doc.styles["Normal"].font.size.pt, 12, "Normal size (pt)")

    with ZipFile(BytesIO(data)) as package:
        check(package.testzip(), None, "ZIP CRC")
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
        styles = ET.fromstring(package.read("word/styles.xml"))
    check([child.tag for child in body], [f"{W}p"] * 4 + [f"{W}sectPr"], "body shape")
    section_xml = body[-1]
    check(
        [child.tag for child in section_xml],
        [f"{W}{name}" for name in ("pgSz", "pgMar", "cols", "docGrid")],
        "section shape",
    )
    cols = section_xml.find(f"{W}cols")
    check((cols.get(f"{W}num", "1"), len(cols)), ("1", 0), "section columns")
    metrics = {}
    for property_name, element, attr, value in PAGE:
        twips = section_xml.find(f"{W}{element}").get(f"{W}{attr}")
        check(twips, str(value), property_name)
        metrics[property_name] = round(Fraction(int(twips) * 64, 20))
    for extent, start, end, expected in (
        ("page_width", "left_margin", "right_margin", 3840),
        ("page_height", "top_margin", "bottom_margin", 4096),
    ):
        check(metrics[extent] - metrics[start] - metrics[end], expected, f"body {extent[5:]}")

    check(styles.find(f"{W}docDefaults"), None, "template document defaults")
    normal = styles.find(f"{W}style[@{W}styleId='Normal']")
    check(normal.get(f"{W}default"), "1", "default paragraph style")
    check(normal.find(f"{W}pPr"), None, "Normal paragraph properties")
    check(normal.find(f"{W}basedOn"), None, "Normal base style")
    run_props = list(normal.find(f"{W}rPr"))
    check(
        [(prop.tag, prop.attrib) for prop in run_props],
        [(f"{W}sz", {f"{W}val": "24"})],
        "Normal run properties",
    )
    for index, (paragraph, (text, flag)) in enumerate(zip(body[:-1], PARAGRAPHS)):
        label = f"paragraph {index}"
        expected = [] if flag is None else [f"{W}pPr"]
        check([child.tag for child in paragraph], expected + [f"{W}r"], label)
        if flag is not None:
            check([child.tag for child in paragraph[0]], [f"{W}pageBreakBefore"], label)
            check(paragraph[0][0].attrib, {} if flag else {f"{W}val": "0"}, label)
        check([child.tag for child in paragraph[-1]], [f"{W}t"], f"{label} run")
        check(paragraph[-1][0].text, text, f"{label} text")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true", help=f"regenerate {FIXTURE.name}")
    args = parser.parse_args()
    generated = generate()
    data = generate() if args.generate else FIXTURE.read_bytes()
    verify(data)
    if data != generated:
        parser.exit(1, "Fixture bytes differ from an independent regeneration\n")
    if args.generate:
        FIXTURE.write_bytes(data)
    print("Fixture OK: page metrics, direct flags, plain runs, and reproducible ZIP bytes")


if __name__ == "__main__":
    main()
