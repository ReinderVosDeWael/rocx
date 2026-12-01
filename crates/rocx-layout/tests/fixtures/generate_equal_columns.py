"""Build and verify independent, guarded two-column rollover fixtures."""

import argparse
from datetime import datetime, timezone
from io import BytesIO
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.enum.section import WD_SECTION_START
from docx.oxml.ns import qn
from docx.shared import Pt, Twips

ROOT = Path(__file__).parent
TEXT = ("A", "B", "C", "D", "E")


def generate(separator):
    doc = Document()
    doc.core_properties.title = "Equal-width column rollover fixture"
    stamp = datetime(2000, 1, 1, tzinfo=timezone.utc)
    doc.core_properties.created = doc.core_properties.modified = stamp
    section = doc.sections[0]
    section.page_width, section.page_height = Twips(1600), Twips(950)
    section.left_margin = section.right_margin = Twips(200)
    section.top_margin = section.bottom_margin = Twips(150)
    properties = section._sectPr
    properties.get_or_add_type().val = WD_SECTION_START.NEW_PAGE
    columns = properties.find(qn("w:cols"))
    columns.attrib.clear()
    for name, value in (("num", "2"), ("space", "120"), ("sep", str(int(separator)))):
        columns.set(qn(f"w:{name}"), value)
    properties.remove(properties.find(qn("w:docGrid")))
    defaults = doc.styles.element.find(qn("w:docDefaults"))
    defaults.getparent().remove(defaults)
    doc.styles["Normal"].font.size = Pt(12)
    for rel in list(doc.part.rels.values()):
        if rel.reltype.rsplit("/", 1)[-1] in {"settings", "stylesWithEffects"}:
            doc.part.drop_rel(rel.rId)
    for value in TEXT:
        doc.add_paragraph(value)

    raw, result = BytesIO(), BytesIO()
    doc.save(raw)
    with ZipFile(raw) as source, ZipFile(result, "w") as target:
        for name in sorted(source.namelist()):
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            target.writestr(entry, source.read(name), ZIP_DEFLATED, compresslevel=9)
    return result.getvalue()


def verify(data, separator):
    doc = Document(BytesIO(data))
    assert len(doc.sections) == 1
    section = doc.sections[0]
    assert section.start_type == WD_SECTION_START.NEW_PAGE
    assert (section.page_width.twips, section.page_height.twips) == (1600, 950)
    assert (section.left_margin.twips, section.right_margin.twips) == (200, 200)
    assert (section.top_margin.twips, section.bottom_margin.twips) == (150, 150)
    assert tuple(p.text for p in doc.paragraphs) == TEXT
    columns = section._sectPr.find(qn("w:cols"))
    assert not len(columns)
    assert (columns.get(qn("w:num")), columns.get(qn("w:space")), columns.get(qn("w:sep"))) == (
        "2", "120", str(int(separator)),
    )
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for suffix in ("", "-separator"):
        path = ROOT / f"physical-equal-columns{suffix}.docx"
        expected = generate(bool(suffix))
        if args.generate:
            path.write_bytes(expected)
        actual = path.read_bytes()
        verify(actual, bool(suffix))
        assert actual == expected, f"{path.name} differs from independent regeneration"


if __name__ == "__main__":
    main()
