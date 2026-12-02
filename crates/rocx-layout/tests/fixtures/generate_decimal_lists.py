"""Generate and independently verify the #109 physical decimal lists fixture."""

import argparse
from datetime import datetime, timezone
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.enum.section import WD_SECTION_START
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_next_page_sections import PAGE_FIELDS, W, check, tags

FIXTURE = Path(__file__).with_name("physical-decimal-lists.docx")
OVERRIDE = Path(__file__).with_name("physical-decimal-start-override.docx")
PAGE = (2200, 4400, 200, 200, 200, 200, 100, 100, 0)
BODY = (
    ("Before", None),
    ("First", 1),
    ("Between", None),
    ("Alpha Delta Alpha Delta", 1),
    ("Other", 2),
    ("Again", 1),
    ("Second", 2),
    ("After", None),
)
LABELS = (None, "1.", None, "2.", "1.", "3.", "2.", None)


def add(parent, name, **attrs):
    child = OxmlElement(f"w:{name}")
    for key, value in attrs.items():
        child.set(qn(f"w:{key}"), str(value))
    parent.append(child)
    return child


def generate(
    number_format="decimal", start=1, *,
    title="Physical decimal lists fixture (#109)", label="%1.", tab="num", override_start=None,
):
    doc = Document()
    doc.core_properties.title = title
    stamp = datetime(2000, 1, 1, tzinfo=timezone.utc)
    doc.core_properties.created = doc.core_properties.modified = stamp

    section = doc.sections[0]
    for (name, _, _), value in zip(PAGE_FIELDS, PAGE):
        setattr(section, name, Twips(value))
    properties = section._sectPr
    properties.attrib.clear()
    properties.get_or_add_type().val = WD_SECTION_START.NEW_PAGE
    columns = properties.find(qn("w:cols"))
    columns.attrib.clear()
    columns.set(qn("w:num"), "1")
    properties.remove(properties.find(qn("w:docGrid")))

    defaults = doc.styles.element.find(qn("w:docDefaults"))
    defaults.clear()
    add(add(add(defaults, "rPrDefault"), "rPr"), "sz", val=24)
    for rel in list(doc.part.rels.values()):
        if rel.reltype.rsplit("/", 1)[-1] in {"settings", "stylesWithEffects"}:
            doc.part.drop_rel(rel.rId)

    # Replace the template catalog; the second instance always uses the abstract start.
    numbering = doc.part.numbering_part.element
    numbering.clear()
    abstract = add(numbering, "abstractNum", abstractNumId=0)
    add(abstract, "multiLevelType", val="singleLevel")
    level = add(abstract, "lvl", ilvl=0)
    add(level, "start", val=start)
    add(level, "numFmt", val=number_format)
    add(level, "suff", val="tab")
    add(level, "lvlText", val=label)
    add(level, "lvlJc", val="left")
    level_props = add(level, "pPr")
    add(add(level_props, "tabs"), "tab", val=tab, pos=600)
    add(level_props, "ind", left=600, hanging=480)
    for id_ in (1, 2):
        instance = add(numbering, "num", numId=id_)
        add(instance, "abstractNumId", val=0)
        if id_ == 1 and override_start is not None:
            add(add(instance, "lvlOverride", ilvl=0), "startOverride", val=override_start)

    for text, id_ in BODY:
        p = doc.add_paragraph(text)
        if id_ is not None:
            num_pr = p._p.get_or_add_pPr().get_or_add_numPr()
            num_pr.get_or_add_ilvl().val = 0
            num_pr.get_or_add_numId().val = id_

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


def verify_node(node, name, attrs=None, children=()):
    expected_attrs = {f"{W}{key}": value for key, value in (attrs or {}).items()}
    check(
        (node.tag, node.attrib, tags(node)),
        (f"{W}{name}", expected_attrs, [f"{W}{child}" for child in children]),
        name,
    )


def verify(data):
    doc = Document(BytesIO(data))
    check(len(doc.sections), 1, "section count")
    section = doc.sections[0]
    check(section.start_type, WD_SECTION_START.NEW_PAGE, "section start")
    for (name, _, _), value in zip(PAGE_FIELDS, PAGE):
        check(getattr(section, name).twips, value, name)
    check(
        [(p.text, tuple(r.text for r in p.runs)) for p in doc.paragraphs],
        [(text, (text,)) for text, _ in BODY],
        "python-docx body text and runs",
    )

    with ZipFile(BytesIO(data)) as package:
        check(package.testzip(), None, "ZIP CRC")
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
        styles = ET.fromstring(package.read("word/styles.xml"))
        rels = ET.fromstring(package.read("word/_rels/document.xml.rels"))
        numbering_rel_type = (
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering"
        )
        numbering_rels = [rel for rel in rels if rel.get("Type") == numbering_rel_type]
        check(
            [(rel.get("Target"), rel.get("TargetMode", "Internal")) for rel in numbering_rels],
            [("numbering.xml", "Internal")],
            "numbering relationship",
        )
        excluded = {"header", "footer", "settings", "stylesWithEffects"}
        relation_types = {rel.get("Type").rsplit("/", 1)[-1] for rel in rels}
        check(relation_types & excluded, set(), "unwanted document relationships")
        numbering = ET.fromstring(package.read("word/numbering.xml"))

    verify_node(body, "body", children=["p"] * len(BODY) + ["sectPr"])
    geometry = {"type": {"val": "nextPage"}, "pgSz": {}, "pgMar": {}, "cols": {"num": "1"}}
    for (_, name, key), value in zip(PAGE_FIELDS, PAGE):
        geometry[name][key] = str(value)
    verify_node(body[-1], "sectPr", children=geometry)
    for node, (name, attrs) in zip(body[-1], geometry.items()):
        verify_node(node, name, attrs)

    defaults = styles.find(f"{W}docDefaults")
    verify_node(defaults, "docDefaults", children=("rPrDefault",))
    verify_node(defaults[0], "rPrDefault", children=("rPr",))
    verify_node(defaults[0][0], "rPr", children=("sz",))
    verify_node(defaults[0][0][0], "sz", {"val": "24"})
    default_paragraphs = [
        style
        for style in styles.findall(f"{W}style")
        if style.get(f"{W}type") == "paragraph" and style.get(f"{W}default") in ("1", "true")
    ]
    check(
        [style.get(f"{W}styleId") for style in default_paragraphs],
        ["Normal"],
        "default paragraph style",
    )
    for name in ("basedOn", "pPr", "rPr"):
        check(default_paragraphs[0].find(f"{W}{name}"), None, f"Normal {name}")

    verify_node(numbering, "numbering", children=("abstractNum", "num", "num"))
    abstract = numbering[0]
    verify_node(abstract, "abstractNum", {"abstractNumId": "0"}, ("multiLevelType", "lvl"))
    verify_node(abstract[0], "multiLevelType", {"val": "singleLevel"})
    level = abstract[1]
    fields = {"start": "1", "numFmt": "decimal", "suff": "tab", "lvlText": "%1.", "lvlJc": "left"}
    verify_node(level, "lvl", {"ilvl": "0"}, [*fields, "pPr"])
    for node, (name, value) in zip(level, fields.items()):
        verify_node(node, name, {"val": value})
    props = level[-1]
    verify_node(props, "pPr", children=("tabs", "ind"))
    verify_node(props[0], "tabs", children=("tab",))
    verify_node(props[0][0], "tab", {"val": "num", "pos": "600"})
    verify_node(props[1], "ind", {"left": "600", "hanging": "480"})
    for id_, instance in enumerate(numbering[1:], 1):
        verify_node(instance, "num", {"numId": str(id_)}, ("abstractNumId",))
        verify_node(instance[0], "abstractNumId", {"val": "0"})

    counters = {}
    labels = []
    start = int(level[0].get(f"{W}val"))
    pattern = level[3].get(f"{W}val")
    for paragraph, (text, id_) in zip(body[:-1], BODY):
        verify_node(paragraph, "p", children=("r",) if id_ is None else ("pPr", "r"))
        run = paragraph[-1]
        verify_node(run, "r", children=("t",))
        verify_node(run[0], "t")
        check(run[0].text, text, "raw body text")
        if id_ is None:
            labels.append(None)
            continue
        verify_node(paragraph[0], "pPr", children=("numPr",))
        num_pr = paragraph[0][0]
        verify_node(num_pr, "numPr", children=("ilvl", "numId"))
        verify_node(num_pr[0], "ilvl", {"val": "0"})
        verify_node(num_pr[1], "numId", {"val": str(id_)})
        actual_id = num_pr[1].get(f"{W}val")
        counters[actual_id] = counters.get(actual_id, start - 1) + 1
        labels.append(pattern.replace("%1", str(counters[actual_id])))
    check(tuple(labels), LABELS, "independent instance labels")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true", help=f"regenerate {FIXTURE.name}")
    args = parser.parse_args()
    data = generate() if args.generate else FIXTURE.read_bytes()
    verify(data)
    if data != generate():
        parser.exit(1, "Fixture bytes differ from a fresh regeneration\n")
    if args.generate:
        FIXTURE.write_bytes(data)
    override = generate(override_start=7)
    if args.generate:
        OVERRIDE.write_bytes(override)
    elif OVERRIDE.read_bytes() != override:
        parser.exit(1, "Start override fixture differs from independent regeneration\n")
    assert [p.text for p in Document(BytesIO(override)).paragraphs] == [text for text, _ in BODY]
    with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(override)) as after:
        name = "word/numbering.xml"
        assert before.namelist() == after.namelist()
        assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {name}
        expected = ET.fromstring(after.read(name))
        first, second = expected.findall(f"{W}num")
        verify_node(first[1], "lvlOverride", {"ilvl": "0"}, ("startOverride",))
        verify_node(first[1][0], "startOverride", {"val": "7"})
        first.remove(first[1])
        assert ET.tostring(expected) == ET.tostring(ET.fromstring(before.read(name)))
        assert len(second) == 1
    print("Fixtures OK: explicit NextPage, independent counters, and a start-only override")


if __name__ == "__main__":
    main()
