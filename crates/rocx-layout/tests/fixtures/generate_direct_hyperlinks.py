"""Generate and verify the independent direct hyperlink fixtures."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_keep_next import W, base_document, deterministic_docx

FIXTURES = {
    "physical-direct-hyperlink.docx": "https://example.invalid/original",
    "physical-direct-hyperlink-alternate.docx": "https://example.invalid/alternate",
}
PREFIX, LINK_TEXT, SUFFIX, AFTER = "See ", "Alpha Delta", " now", "After"
MAIN = "word/document.xml"
MAIN_RELS = "word/_rels/document.xml.rels"
REL = "{http://schemas.openxmlformats.org/package/2006/relationships}"
SPACE = "{http://www.w3.org/XML/1998/namespace}space"


def generate(target):
    doc = base_document("Physical direct hyperlink fixture (#131)")
    paragraph = doc.add_paragraph(PREFIX)
    link = OxmlElement("w:hyperlink")
    link.set(qn("r:id"), doc.part.relate_to(target, RT.HYPERLINK, is_external=True))
    link.append(paragraph.add_run(LINK_TEXT)._r)
    paragraph._p.append(link)
    paragraph.add_run(SUFFIX)
    doc.add_paragraph(AFTER)
    return deterministic_docx(doc)


def verify_plain_run(run, text):
    assert run.tag == f"{W}r" and not run.attrib
    assert [child.tag for child in run] == [f"{W}t"]
    assert run[0].text == text and not len(run[0])
    assert run[0].attrib == ({SPACE: "preserve"} if text != text.strip() else {})


def verify(data, target):
    doc = Document(BytesIO(data))
    section, = doc.sections
    assert (section.page_width.twips, section.page_height.twips) == (1600, 1250)
    margins = (section.left_margin, section.right_margin, section.top_margin, section.bottom_margin)
    assert all(margin.twips == 200 for margin in margins)
    assert section.gutter.twips == 0
    assert doc.styles["Normal"].font.size.pt == 12
    first, second = doc.paragraphs
    assert (first.text, second.text) == ("See Alpha Delta now", "After")
    assert [run.text for run in first.runs] == [PREFIX, SUFFIX]
    assert [run.text for run in second.runs] == [AFTER]
    link, = first.hyperlinks
    assert link.text == first.text[4:15] == LINK_TEXT
    assert [run.text for run in link.runs] == [LINK_TEXT]
    assert link.url == target
    assert not second.hyperlinks

    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read(MAIN)).find(f"{W}body")
        relationships = ET.fromstring(package.read(MAIN_RELS))
        styles = ET.fromstring(package.read("word/styles.xml"))

    assert styles.find(f"{W}docDefaults") is None
    normal = styles.find(f"{W}style[@{W}styleId='Normal']")
    assert normal.get(f"{W}default") == "1"
    assert normal.find(f"{W}basedOn") is None
    assert normal.find(f"{W}pPr") is None
    assert [(node.tag, node.attrib) for node in normal.find(f"{W}rPr")] == [
        (f"{W}sz", {f"{W}val": "24"}),
    ]
    assert [child.tag for child in body] == [f"{W}p", f"{W}p", f"{W}sectPr"]
    prefix, link, suffix = body[0]
    assert link.tag == f"{W}hyperlink"
    relationship_id = link.get(qn("r:id"))
    assert relationship_id == "rId9"
    assert link.attrib == {qn("r:id"): relationship_id}
    link_run, = link
    after, = body[1]
    for run, text in ((prefix, PREFIX), (link_run, LINK_TEXT), (suffix, SUFFIX), (after, AFTER)):
        verify_plain_run(run, text)
    assert relationships.tag == f"{REL}Relationships"
    selected, = relationships.findall(f"{REL}Relationship[@Id='{relationship_id}']")
    assert selected.attrib == {
        "Id": relationship_id,
        "Type": RT.HYPERLINK,
        "Target": target,
        "TargetMode": "External",
    }
    assert relationships.findall(f"{REL}Relationship[@Type='{RT.HYPERLINK}']") == [selected]


def verify_target_only(original, alternate, original_target, alternate_target):
    with ZipFile(BytesIO(original)) as left, ZipFile(BytesIO(alternate)) as right:
        assert left.namelist() == right.namelist()
        for name in left.namelist():
            expected = left.read(name)
            if name == MAIN_RELS:
                old = f'Target="{original_target}"'.encode()
                new = f'Target="{alternate_target}"'.encode()
                assert expected.count(old) == 1
                expected = expected.replace(old, new)
            assert expected == right.read(name), name


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    generated = {name: generate(target) for name, target in FIXTURES.items()}
    for name, data in generated.items():
        verify(data, FIXTURES[name])
    verify_target_only(*generated.values(), *FIXTURES.values())
    for name, data in generated.items():
        fixture = Path(__file__).with_name(name)
        if args.generate:
            fixture.write_bytes(data)
        elif data != fixture.read_bytes():
            parser.exit(1, f"{name}: bytes differ from independent regeneration\n")
    print("Fixtures OK: reproducible ZIPs, exact direct runs and external relationship, target-only change")
