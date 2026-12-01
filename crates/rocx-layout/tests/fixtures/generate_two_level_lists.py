"""Generate and verify independent two-level decimal list fixtures for #156."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document

from generate_decimal_lists import PAGE, add, generate as guarded_document
from generate_next_page_sections import PAGE_FIELDS, W, check

HERE = Path(__file__).parent
FILES = ("physical-two-level-lists.docx", "physical-two-level-lists-alt.docx")
BODY = (
    ("Alpha", 7, 0), ("Child", 7, 1), ("Plain", None, None),
    ("Other", 8, 0), ("Branch", 8, 1), ("Nested", 7, 1),
    ("Next", 7, 0), ("Again", 7, 1),
)


def generate(child_start):
    doc = Document(BytesIO(guarded_document()))
    doc.core_properties.title = "Physical two-level decimal lists fixture (#156)"
    body = doc._element.body
    for paragraph in list(doc.paragraphs):
        body.remove(paragraph._p)
    numbering = doc.part.numbering_part.element
    numbering.clear()
    abstract = add(numbering, "abstractNum", abstractNumId=0)
    add(abstract, "multiLevelType", val="multilevel")
    for level_index, start, text, indent in (
        (0, 2, "%1.", 720), (1, child_start, "%1.%2.", 1440)
    ):
        level = add(abstract, "lvl", ilvl=level_index)
        add(level, "start", val=start)
        add(level, "numFmt", val="decimal")
        add(level, "suff", val="tab")
        add(level, "lvlText", val=text)
        add(level, "lvlJc", val="left")
        props = add(level, "pPr")
        add(add(props, "tabs"), "tab", val="num", pos=indent)
        add(props, "ind", left=indent, hanging=600)
    for instance in (7, 8):
        add(add(numbering, "num", numId=instance), "abstractNumId", val=0)
    for text, instance, level in BODY:
        paragraph = doc.add_paragraph(text)
        if instance is not None:
            num = paragraph._p.get_or_add_pPr().get_or_add_numPr()
            num.get_or_add_ilvl().val = level
            num.get_or_add_numId().val = instance
    raw, result = BytesIO(), BytesIO()
    doc.save(raw)
    with ZipFile(raw) as source, ZipFile(result, "w") as target:
        for name in sorted(source.namelist()):
            info = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o600 << 16
            target.writestr(info, source.read(name), ZIP_DEFLATED, compresslevel=9)
    return result.getvalue()


def verify(data, child_start):
    doc = Document(BytesIO(data))
    check(len(doc.sections), 1, "section count")
    for (name, _, _), value in zip(PAGE_FIELDS, PAGE):
        check(getattr(doc.sections[0], name).twips, value, name)
    actual = []
    for paragraph in doc.paragraphs:
        props = paragraph._p.pPr
        num = props.numPr if props is not None else None
        actual.append((paragraph.text, int(num.numId.val) if num is not None else None,
                       int(num.ilvl.val) if num is not None else None))
    check(tuple(actual), BODY, "python-docx body and direct numbering")
    with ZipFile(BytesIO(data)) as package:
        check(package.testzip(), None, "ZIP CRC")
        rels = ET.fromstring(package.read("word/_rels/document.xml.rels"))
        reltype = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering"
        check([(r.get("Target"), r.get("TargetMode", "Internal")) for r in rels
               if r.get("Type") == reltype], [("numbering.xml", "Internal")],
              "numbering relationship")
        numbering = ET.fromstring(package.read("word/numbering.xml"))
    check([node.tag for node in numbering], [W + "abstractNum", W + "num", W + "num"],
          "numbering catalog")
    abstract = numbering[0]
    check(abstract.attrib, {W + "abstractNumId": "0"}, "abstract id")
    check([node.tag for node in abstract], [W + "multiLevelType", W + "lvl", W + "lvl"],
          "multilevel structure")
    check(abstract[0].attrib, {W + "val": "multilevel"}, "multilevel type")
    for level, index, start, pattern, indent in zip(
        abstract[1:], (0, 1), (2, child_start), ("%1.", "%1.%2."), (720, 1440)
    ):
        check(level.attrib, {W + "ilvl": str(index)}, "level index")
        check([node.tag for node in level],
              [W + n for n in ("start", "numFmt", "suff", "lvlText", "lvlJc", "pPr")],
              "level fields; no explicit restart")
        for node, value in zip(level[:5], (str(start), "decimal", "tab", pattern, "left")):
            check(node.attrib, {W + "val": value}, "level value")
        props = level[-1]
        check([node.tag for node in props], [W + "tabs", W + "ind"], "level properties")
        check([(node.tag, node.attrib) for node in props[0]],
              [(W + "tab", {W + "val": "num", W + "pos": str(indent)})], "number tab")
        check(props[1].attrib, {W + "left": str(indent), W + "hanging": "600"}, "indent")
    for instance, id_ in zip(numbering[1:], (7, 8)):
        check(instance.attrib, {W + "numId": str(id_)}, "instance id")
        check([(node.tag, node.attrib) for node in instance],
              [(W + "abstractNumId", {W + "val": "0"})], "instance without overrides")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    fixtures = [generate(start) for start in (3, 4)]
    for name, data, start in zip(FILES, fixtures, (3, 4)):
        verify(data, start)
        path = HERE / name
        if args.generate:
            path.write_bytes(data)
        else:
            check(path.read_bytes(), data, f"{name} reproducibility")
    with ZipFile(BytesIO(fixtures[0])) as base, ZipFile(BytesIO(fixtures[1])) as alt:
        check(base.namelist(), alt.namelist(), "package entries")
        check([n for n in base.namelist() if base.read(n) != alt.read(n)],
              ["word/numbering.xml"], "changed package parts")
        first = ET.fromstring(base.read("word/numbering.xml"))
        second = ET.fromstring(alt.read("word/numbering.xml"))
        second.find(f"{W}abstractNum/{W}lvl[@{W}ilvl='1']/{W}start").set(W + "val", "3")
        check(ET.tostring(first), ET.tostring(second), "only child start differs")
    print("Fixtures OK: two independent instances; only child start differs")


if __name__ == "__main__":
    main()
