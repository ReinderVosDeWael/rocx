"""Generate and independently verify the #107 default page stories fixture."""

import argparse
from datetime import datetime, timezone
from io import BytesIO
from pathlib import Path
from posixpath import join, normpath
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.enum.section import WD_SECTION_START
from docx.enum.text import WD_ALIGN_PARAGRAPH
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_next_page_sections import PAGE_FIELDS, W, check, tags

FIXTURE = Path(__file__).with_name("physical-default-page-stories.docx")
REL_TYPE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
R = f"{{{REL_TYPE}}}"
PAGES = (
    (1600, 3080, 200, 200, 1000, 720, 160, 160, 0),
    (2480, 3360, 240, 320, 1040, 760, 200, 200, 0),
)
BODY = (
    ("Row 1", "Row 2", "Row 3", "Row 4", "Row 5", "Row 6", "Row 7"),
    ("Row 8", "Row 9"),
)
STORIES = {"header": "Alpha Delta", "footer": "Footer"}
DIRECT_ALIGNMENT = {
    "aligned": {"header": WD_ALIGN_PARAGRAPH.CENTER, "footer": WD_ALIGN_PARAGRAPH.RIGHT},
    "justified": {"header": WD_ALIGN_PARAGRAPH.CENTER, "footer": WD_ALIGN_PARAGRAPH.JUSTIFY},
}


def generate(alignment_fixture=None):
    doc = Document()
    doc.core_properties.title = "Physical default page stories fixture (#107)"
    stamp = datetime(2000, 1, 1, tzinfo=timezone.utc)
    doc.core_properties.created = doc.core_properties.modified = stamp

    for text in BODY[0]:
        last = doc.add_paragraph(text)
    doc.add_section(WD_SECTION_START.NEW_PAGE)
    separator = doc.paragraphs[-1]._p
    # Put section 0's properties on its last text paragraph, as in #105.
    last._p.get_or_add_pPr().append(separator.pPr.sectPr)
    separator.getparent().remove(separator)
    for text in BODY[1]:
        doc.add_paragraph(text)

    for section, page in zip(doc.sections, PAGES):
        for (name, _, _), value in zip(PAGE_FIELDS, page):
            setattr(section, name, Twips(value))
        properties = section._sectPr
        properties.get_or_add_type().val = WD_SECTION_START.NEW_PAGE
        columns = properties.find(qn("w:cols"))
        columns.attrib.clear()
        columns.set(qn("w:num"), "1")
        properties.remove(properties.find(qn("w:docGrid")))
    for role, text in STORIES.items():
        story = getattr(doc.sections[0], role)
        # The stock story's first paragraph is styled; replace it with plain text.
        placeholder = story.paragraphs[0]._p
        paragraph = story.add_paragraph(text)
        if alignment_fixture:
            paragraph.alignment = DIRECT_ALIGNMENT[alignment_fixture][role]
        placeholder.getparent().remove(placeholder)

    defaults = doc.styles.element.find(qn("w:docDefaults"))
    defaults.clear()
    rpr_default = OxmlElement("w:rPrDefault")
    rpr = OxmlElement("w:rPr")
    size = OxmlElement("w:sz")
    size.set(qn("w:val"), "24")
    rpr.append(size)
    rpr_default.append(rpr)
    defaults.append(rpr_default)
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


def verify_plain(paragraph, text, label, *, boundary=False, alignment=None):
    check(paragraph.tag, f"{W}p", f"{label} tag")
    check(paragraph.attrib, {}, f"{label} attributes")
    check(tags(paragraph), ([f"{W}pPr"] if boundary or alignment is not None else []) + [f"{W}r"], label)
    if boundary:
        check(paragraph[0].attrib, {}, f"{label} properties attributes")
        check(tags(paragraph[0]), [f"{W}sectPr"], f"{label} properties")
    if alignment is not None:
        props = paragraph[0]
        check((props.attrib, tags(props)), ({}, [f"{W}jc"]), f"{label} properties")
        check((props[0].attrib, len(props[0])), ({f"{W}val": alignment}, 0), f"{label} alignment")
    run = paragraph[-1]
    check(run.attrib, {}, f"{label} run attributes")
    check(tags(run), [f"{W}t"], f"{label} run")
    check((run[0].attrib, len(run[0]), run[0].text), ({}, 0, text), f"{label} text")


def verify(data, alignment_fixture=None):
    doc = Document(BytesIO(data))
    check(len(doc.sections), 2, "section count")
    for i, (section, page) in enumerate(zip(doc.sections, PAGES)):
        check(section.start_type, WD_SECTION_START.NEW_PAGE, f"section {i} start")
        for (name, _, _), value in zip(PAGE_FIELDS, page):
            check(getattr(section, name).twips, value, f"section {i} {name}")
    texts = BODY[0] + BODY[1]
    check(
        tuple(tuple(r.text for r in p.runs) for p in doc.paragraphs),
        tuple((text,) for text in texts),
        "body runs",
    )
    for role, text in STORIES.items():
        alignment = DIRECT_ALIGNMENT[alignment_fixture][role] if alignment_fixture else None
        original, inherited = (getattr(section, role) for section in doc.sections)
        check(
            (original.is_linked_to_previous, inherited.is_linked_to_previous),
            (False, True),
            f"{role} inheritance",
        )
        for story in (original, inherited):
            check(
                [tuple(r.text for r in p.runs) for p in story.paragraphs],
                [(text,)],
                f"{role} effective text",
            )
            check(story.paragraphs[0].alignment, alignment, f"{role} direct alignment")
        check(original.part is inherited.part, True, f"{role} shared physical part")

    with ZipFile(BytesIO(data)) as package:
        check(package.testzip(), None, "ZIP CRC")
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
        styles = ET.fromstring(package.read("word/styles.xml"))
        rels = ET.fromstring(package.read("word/_rels/document.xml.rels"))
        check(tags(body), [f"{W}p"] * len(texts) + [f"{W}sectPr"], "body shape")
        boundary = len(BODY[0]) - 1
        for i, text in enumerate(texts):
            verify_plain(body[i], text, f"body paragraph {i}", boundary=i == boundary)

        by_id = {rel.get("Id"): rel for rel in rels}
        check(len(by_id), len(rels), "unique document relationship IDs")
        story_ids = {
            id_ for id_, rel in by_id.items()
            if rel.get("Type").rsplit("/", 1)[-1] in STORIES
        }
        check(
            {rel.get("Type").rsplit("/", 1)[-1] for rel in rels}
            & {"settings", "stylesWithEffects"},
            set(),
            "unwanted document relationships",
        )
        selected = set()
        targets = set()
        for i, (section, page) in enumerate(zip((body[boundary][0][0], body[-1]), PAGES)):
            roles = list(STORIES) if i == 0 else []
            expected = {
                "type": {f"{W}val": "nextPage"},
                "pgSz": {},
                "pgMar": {},
                "cols": {f"{W}num": "1"},
            }
            for (_, element, attr), value in zip(PAGE_FIELDS, page):
                expected[element][f"{W}{attr}"] = str(value)
            check(
                tags(section),
                [f"{W}{role}Reference" for role in roles] + [f"{W}{name}" for name in expected],
                f"section {i} properties",
            )
            for child in section:
                check(len(child), 0, f"section {i} property children")
            for child in section[len(roles):]:
                name = child.tag.removeprefix(W)
                check(child.attrib, expected[name], f"section {i} {name}")
            for role, reference in zip(roles, section):
                id_ = reference.get(f"{R}id")
                check(
                    reference.attrib,
                    {f"{W}type": "default", f"{R}id": id_},
                    f"{role} reference attributes",
                )
                check(id_ in story_ids, True, f"{role} relationship ID")
                rel = by_id[id_]
                check(rel.get("Type"), f"{REL_TYPE}/{role}", f"{role} relationship type")
                check(rel.get("TargetMode", "Internal"), "Internal", f"{role} target mode")
                target = normpath(join("word", rel.get("Target"))).lstrip("/")
                check(target, f"word/{role}1.xml", f"{role} relationship target")
                selected.add(id_)
                targets.add(target)
                root = ET.fromstring(package.read(target))
                check(root.tag, f"{W}{'hdr' if role == 'header' else 'ftr'}", f"{role} root")
                check(tags(root), [f"{W}p"], f"{role} part shape")
                alignment = DIRECT_ALIGNMENT[alignment_fixture][role] if alignment_fixture else None
                verify_plain(
                    root[0], STORIES[role], role,
                    alignment=alignment.xml_value if alignment is not None else None,
                )
        check(story_ids, selected, "only the selected story relationships")
        check(
            {name for name in package.namelist() if name.startswith(("word/header", "word/footer"))},
            targets,
            "only the two referenced story parts",
        )

    defaults = styles.find(f"{W}docDefaults")
    rpr_default = defaults.find(f"{W}rPrDefault")
    rpr = rpr_default.find(f"{W}rPr")
    for element, child in ((defaults, "rPrDefault"), (rpr_default, "rPr"), (rpr, "sz")):
        check((element.attrib, tags(element)), ({}, [f"{W}{child}"]), f"{element.tag} shape")
    check((rpr[0].attrib, len(rpr[0])), ({f"{W}val": "24"}, 0), "Latin size")
    normal = styles.find(f"{W}style[@{W}styleId='Normal']")
    check((normal.get(f"{W}default"), normal.get(f"{W}type")), ("1", "paragraph"), "Normal")
    for name in ("basedOn", "pPr", "rPr"):
        check(normal.find(f"{W}{name}"), None, f"Normal {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true", help="regenerate the selected fixture")
    parser.add_argument("--alignment-fixture", choices=DIRECT_ALIGNMENT)
    args = parser.parse_args()
    mode = args.alignment_fixture
    fixture = FIXTURE.with_name(f"physical-{mode}-page-stories.docx") if mode else FIXTURE
    data = generate(mode) if args.generate else fixture.read_bytes()
    verify(data, mode)
    if data != generate(mode):
        parser.exit(1, "Fixture bytes differ from a fresh regeneration\n")
    if mode:
        with ZipFile(FIXTURE) as default, ZipFile(BytesIO(data)) as formatted:
            check(formatted.namelist(), default.namelist(), "package part names")
            check(
                {name for name in default.namelist() if default.read(name) != formatted.read(name)},
                {"word/header1.xml", "word/footer1.xml"},
                "changed part payloads",
            )
    if args.generate:
        fixture.write_bytes(data)
    print("Fixture OK: two NextPage sections, shared default stories, 12 pt defaults, reproducible ZIP")


if __name__ == "__main__":
    main()
