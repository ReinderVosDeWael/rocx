"""Generate and independently verify the #104 keep-lines fixture."""

import argparse
from datetime import datetime, timezone
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Pt, Twips

FIXTURE = Path(__file__).with_name("physical-keep-lines.docx")
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
PAGE = (
    ("page_width", "pgSz", "w", 1600),
    ("page_height", "pgSz", "h", 1600),
    ("left_margin", "pgMar", "left", 200),
    ("right_margin", "pgMar", "right", 200),
    ("top_margin", "pgMar", "top", 200),
    ("bottom_margin", "pgMar", "bottom", 200),
    ("header_distance", "pgMar", "header", 100),
    ("footer_distance", "pgMar", "footer", 100),
    ("gutter", "pgMar", "gutter", 0),
)
PARAGRAPHS = (("Alpha Delta", None), ("Bravo Foxtrot Gamma", True))


def generate():
    doc = Document()
    doc.core_properties.title = "Physical keep-lines fixture (#104)"
    stamp = datetime(2000, 1, 1, tzinfo=timezone.utc)
    doc.core_properties.created = doc.core_properties.modified = stamp
    section = doc.sections[0]
    for property_name, _, _, value in PAGE:
        setattr(section, property_name, Twips(value))

    # Only Normal supplies a size; there are no inherited paragraph flags
    # or spacing. Leave each text in a single plain run.
    defaults = doc.styles.element.find(qn("w:docDefaults"))
    defaults.getparent().remove(defaults)
    doc.styles["Normal"].font.size = Pt(12)
    for text, keep in PARAGRAPHS:
        paragraph = doc.add_paragraph(text)
        if keep is not None:
            paragraph.paragraph_format.keep_together = keep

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
        tuple((p.text, p.paragraph_format.keep_together) for p in doc.paragraphs),
        PARAGRAPHS,
        "paragraph text and keep-lines flags",
    )
    check([len(p.runs) for p in doc.paragraphs], [1, 1], "run counts")
    check(doc.styles["Normal"].font.size.pt, 12, "Normal size (pt)")

    with ZipFile(BytesIO(data)) as package:
        check(package.testzip(), None, "ZIP CRC")
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
        styles = ET.fromstring(package.read("word/styles.xml"))

    check([child.tag for child in body], [f"{W}p"] * 2 + [f"{W}sectPr"], "body shape")
    section_xml = body[-1]
    check(
        [child.tag for child in section_xml],
        [f"{W}{name}" for name in ("pgSz", "pgMar", "cols", "docGrid")],
        "section shape",
    )
    cols = section_xml.find(f"{W}cols")
    check((cols.get(f"{W}num", "1"), len(cols)), ("1", 0), "section columns")
    for property_name, element, attr, value in PAGE:
        check(section_xml.find(f"{W}{element}").get(f"{W}{attr}"), str(value), property_name)

    check(styles.find(f"{W}docDefaults"), None, "document defaults")
    normal = styles.find(f"{W}style[@{W}styleId='Normal']")
    check(normal.get(f"{W}default"), "1", "default paragraph style")
    check(normal.find(f"{W}basedOn"), None, "Normal base style")
    check(normal.find(f"{W}pPr"), None, "Normal paragraph properties")
    check(
        [(prop.tag, prop.attrib) for prop in normal.find(f"{W}rPr")],
        [(f"{W}sz", {f"{W}val": "24"})],
        "Normal run properties",
    )
    for index, (paragraph, (text, keep)) in enumerate(zip(body[:-1], PARAGRAPHS)):
        label = f"paragraph {index}"
        expected = [] if keep is None else [f"{W}pPr"]
        check([child.tag for child in paragraph], expected + [f"{W}r"], label)
        if keep is not None:
            check([child.tag for child in paragraph[0]], [f"{W}keepLines"], label)
            check(paragraph[0][0].attrib, {}, f"{label} keepLines attributes")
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
    print("Fixture OK: page metrics, direct keepLines, plain runs, and reproducible ZIP bytes")


if __name__ == "__main__":
    main()
