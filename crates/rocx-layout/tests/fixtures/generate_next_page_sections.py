"""Generate and independently verify the #105 NextPage section fixture."""

import argparse
from datetime import datetime, timezone
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.enum.section import WD_SECTION_START
from docx.oxml.ns import qn
from docx.shared import Pt, Twips

FIXTURE = Path(__file__).with_name("physical-next-page-sections.docx")
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
PAGE_FIELDS = (
    ("page_width", "pgSz", "w"),
    ("page_height", "pgSz", "h"),
    ("left_margin", "pgMar", "left"),
    ("right_margin", "pgMar", "right"),
    ("top_margin", "pgMar", "top"),
    ("bottom_margin", "pgMar", "bottom"),
    ("header_distance", "pgMar", "header"),
    ("footer_distance", "pgMar", "footer"),
    ("gutter", "pgMar", "gutter"),
)
PAGES = (
    (1600, 1800, 200, 200, 200, 240, 100, 100, 0),
    (2480, 2200, 240, 320, 280, 360, 120, 120, 0),
)
PARAGRAPHS = ("First", "Alpha Delta", "Alpha Delta", "Second")
BODY_RANGES = ((0, 2), (2, 4))


def generate():
    doc = Document()
    doc.core_properties.title = "Physical NextPage sections fixture (#105)"
    stamp = datetime(2000, 1, 1, tzinfo=timezone.utc)
    doc.core_properties.created = doc.core_properties.modified = stamp

    doc.add_paragraph(PARAGRAPHS[0])
    last = doc.add_paragraph(PARAGRAPHS[1])
    doc.add_section(WD_SECTION_START.NEW_PAGE)
    separator = doc.paragraphs[-1]._p
    # The break's paragraph belongs to the section it closes. Move the
    # properties onto that section's last text paragraph, not the next one.
    last._p.get_or_add_pPr().append(separator.pPr.sectPr)
    separator.getparent().remove(separator)
    for text in PARAGRAPHS[2:]:
        doc.add_paragraph(text)

    for section, page in zip(doc.sections, PAGES):
        for (property_name, _, _), value in zip(PAGE_FIELDS, page):
            setattr(section, property_name, Twips(value))
        properties = section._sectPr
        # python-docx's start_type setter omits the default NEW_PAGE value.
        properties.get_or_add_type().val = WD_SECTION_START.NEW_PAGE
        columns = properties.find(qn("w:cols"))
        columns.attrib.clear()
        columns.set(qn("w:num"), "1")
        properties.remove(properties.find(qn("w:docGrid")))

    # Normal supplies only 12 pt. Drop the alternate template styles and the
    # document settings part so neither introduces additional flow formatting.
    defaults = doc.styles.element.find(qn("w:docDefaults"))
    defaults.getparent().remove(defaults)
    doc.styles["Normal"].font.size = Pt(12)
    for rel in list(doc.part.rels.values()):
        if rel.reltype.rsplit("/", 1)[-1] in {"settings", "stylesWithEffects"}:
            doc.part.drop_rel(rel.rId)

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


def check(actual, expected, label):
    if actual != expected:
        raise ValueError(f"{label}: expected {expected!r}, got {actual!r}")


def tags(element):
    return [child.tag for child in element]


def verify(data):
    doc = Document(BytesIO(data))
    check(len(doc.sections), 2, "section count")
    for i, (section, page) in enumerate(zip(doc.sections, PAGES)):
        check(section.start_type, WD_SECTION_START.NEW_PAGE, f"section {i} start")
        for (property_name, _, _), value in zip(PAGE_FIELDS, page):
            check(getattr(section, property_name).twips, value, f"section {i} {property_name}")
    check(tuple(p.text for p in doc.paragraphs), PARAGRAPHS, "paragraph text")
    check([len(p.runs) for p in doc.paragraphs], [1] * 4, "run counts")
    check(doc.styles["Normal"].font.size.pt, 12, "Normal size (pt)")

    with ZipFile(BytesIO(data)) as package:
        check(package.testzip(), None, "ZIP CRC")
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
        styles = ET.fromstring(package.read("word/styles.xml"))
        rels = ET.fromstring(package.read("word/_rels/document.xml.rels"))
        excluded = {"header", "footer", "settings", "stylesWithEffects"}
        relation_types = {rel.get("Type").rsplit("/", 1)[-1] for rel in rels}
        check(relation_types & excluded, set(), "unwanted document relationships")
        check(
            [name for name in package.namelist() if name.startswith(("word/header", "word/footer"))],
            [],
            "header/footer parts",
        )

    check(tags(body), [f"{W}p"] * 4 + [f"{W}sectPr"], "body shape")
    sections = []
    start = 0
    for index, paragraph in enumerate(body[:-1]):
        label = f"paragraph {index}"
        props = paragraph.find(f"{W}pPr")
        check(tags(paragraph), ([f"{W}pPr"] if props is not None else []) + [f"{W}r"], label)
        check(paragraph.attrib, {}, f"{label} attributes")
        if props is not None:
            check(tags(props), [f"{W}sectPr"], f"{label} properties")
            sections.append(((start, index + 1), props[0]))
            start = index + 1
        run = paragraph[-1]
        check(tags(run), [f"{W}t"], f"{label} run")
        check(run.attrib, {}, f"{label} run attributes")
        check(run[0].text, PARAGRAPHS[index], f"{label} text")
    sections.append(((start, len(body) - 1), body[-1]))
    check(tuple(body_range for body_range, _ in sections), BODY_RANGES, "physical section ranges")

    for i, ((_, properties), page) in enumerate(zip(sections, PAGES)):
        label = f"section {i}"
        expected = {
            "type": {f"{W}val": "nextPage"},
            "pgSz": {},
            "pgMar": {},
            "cols": {f"{W}num": "1"},
        }
        check(tags(properties), [f"{W}{name}" for name in expected], f"{label} properties")
        for (_, element, attr), value in zip(PAGE_FIELDS, page):
            expected[element][f"{W}{attr}"] = str(value)
        for child in properties:
            name = child.tag.removeprefix(W)
            check(child.attrib, expected[name], f"{label} {name}")
            check(len(child), 0, f"{label} {name} children")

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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true", help=f"regenerate {FIXTURE.name}")
    args = parser.parse_args()
    data = generate() if args.generate else FIXTURE.read_bytes()
    verify(data)
    if data != generate():
        parser.exit(1, "Fixture bytes differ from an independent regeneration\n")
    if args.generate:
        FIXTURE.write_bytes(data)
    print(
        "Fixture OK: two NextPage sections, ranges [0, 2) and [2, 4), "
        "distinct page metrics, plain runs, and reproducible ZIP bytes"
    )


if __name__ == "__main__":
    main()
