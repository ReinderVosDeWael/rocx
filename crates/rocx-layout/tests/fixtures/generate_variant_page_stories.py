"""Generate and independently verify the #127 first/even page stories fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from posixpath import join, normpath
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import CONTENT_TYPE as CT, RELATIONSHIP_TYPE as RT
from docx.opc.packuri import PackURI
from docx.oxml import OxmlElement
from docx.parts.settings import SettingsPart
from docx.shared import Twips

from generate_default_page_stories import BODY, PAGES, R, REL_TYPE, STORIES, verify_plain
from generate_default_page_stories import generate as generate_default
from generate_keep_next import deterministic_docx
from generate_next_page_sections import PAGE_FIELDS, W, check, tags

FIXTURE = Path(__file__).with_name("physical-variant-page-stories.docx")
SETTINGS_PATH = "/word/config/page-story-settings.xml"
FIRST_HEIGHT = 2720  # 1000 twips of body, or 3200 layout units.
STORY_TEXT = {
    ("header", "default"): STORIES["header"],
    ("header", "first"): "First",
    ("header", "even"): "Even",
    ("footer", "default"): STORIES["footer"],
}
ROW_HEIGHT = 894  # 12 pt with the pinned #107 font, in 1/64 pt units.


def generate():
    doc = Document(BytesIO(generate_default()))
    doc.core_properties.title = "Physical first/even page stories fixture (#127)"
    first_section = doc.sections[0]
    first_section.page_height = Twips(FIRST_HEIGHT)
    for section in doc.sections:
        section.different_first_page_header_footer = True

    for variant in ("first", "even"):
        header = getattr(first_section, f"{variant}_page_header")
        placeholder = header.paragraphs[0]._p
        header.add_paragraph(STORY_TEXT["header", variant])
        placeholder.getparent().remove(placeholder)

    # #107 removed settings. Restore only the needed flag at a non-default URI.
    settings = SettingsPart(
        PackURI(SETTINGS_PATH), CT.WML_SETTINGS, OxmlElement("w:settings"), doc.part.package
    )
    doc.part.relate_to(settings, RT.SETTINGS)
    doc.settings.odd_and_even_pages_header_footer = True
    return deterministic_docx(doc)


def selected_part(package, relationship, role):
    check(relationship.get("Type"), f"{REL_TYPE}/{role}", f"{role} relationship type")
    check(relationship.get("TargetMode", "Internal"), "Internal", f"{role} target mode")
    path = normpath(join("word", relationship.get("Target"))).lstrip("/")
    return path, ET.fromstring(package.read(path))


def verify(data):
    with ZipFile(BytesIO(data)) as package, ZipFile(BytesIO(generate_default())) as base:
        check(package.testzip(), None, "ZIP CRC")
        for path in ("word/styles.xml", "word/header1.xml", "word/footer1.xml"):
            check(package.read(path), base.read(path), f"unchanged #107 {path}")
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
        rels = ET.fromstring(package.read("word/_rels/document.xml.rels"))
        by_id = {rel.get("Id"): rel for rel in rels}
        check(len(by_id), len(rels), "unique document relationship IDs")
        (settings_rel,) = [rel for rel in rels if rel.get("Type") == RT.SETTINGS]
        settings_path, settings = selected_part(package, settings_rel, "settings")
        check(settings_path, SETTINGS_PATH.lstrip("/"), "relationship-selected settings path")
        check("word/settings.xml" in package.namelist(), False, "no conventional settings part")
        check(
            (settings.tag, settings.attrib, tags(settings)),
            (f"{W}settings", {}, [f"{W}evenAndOddHeaders"]),
            "minimal settings",
        )
        check((settings[0].attrib, len(settings[0])), ({}, 0), "enabled odd/even flag")

        texts = BODY[0] + BODY[1]
        boundary = len(BODY[0]) - 1
        check(tags(body), [f"{W}p"] * len(texts) + [f"{W}sectPr"], "body shape")
        for i, text in enumerate(texts):
            verify_plain(body[i], text, f"body paragraph {i}", boundary=i == boundary)

        local_stories = []
        targets = set()
        story_ids = set()
        for i, section in enumerate((body[boundary][0][0], body[-1])):
            refs = [
                child for child in section
                if child.tag in {f"{W}headerReference", f"{W}footerReference"}
            ]
            check(
                tags(section[len(refs):]),
                [f"{W}{name}" for name in ("type", "pgSz", "pgMar", "cols", "titlePg")],
                f"section {i} direct properties",
            )
            for name, attrs in (
                ("type", {f"{W}val": "nextPage"}),
                ("cols", {f"{W}num": "1"}),
                ("titlePg", {}),
            ):
                child = section.find(f"{W}{name}")
                check((child.attrib, len(child)), (attrs, 0), f"section {i} {name}")

            local = {}
            for ref in refs:
                role = ref.tag.removeprefix(W).removesuffix("Reference")
                variant, ref_id = ref.get(f"{W}type"), ref.get(f"{R}id")
                check(
                    (ref.attrib, len(ref)),
                    ({f"{W}type": variant, f"{R}id": ref_id}, 0),
                    "direct story reference",
                )
                target, root = selected_part(package, by_id[ref_id], role)
                check(root.tag, f"{W}{'hdr' if role == 'header' else 'ftr'}", f"{role} part root")
                check(tags(root), [f"{W}p"], f"{role} part shape")
                text = STORY_TEXT[role, variant]
                verify_plain(root[0], text, f"{variant} {role}")
                local[role, variant] = text
                targets.add(target)
                story_ids.add(ref_id)
            check(len(refs), len(local), f"section {i} distinct story slots")
            check(local, STORY_TEXT if i == 0 else {}, f"section {i} stored story slots")
            local_stories.append(local)
        check(len(targets), len(STORY_TEXT), "distinct physical parts")
        check(
            story_ids,
            {id_ for id_, rel in by_id.items() if rel.get("Type") in {RT.HEADER, RT.FOOTER}},
            "only referenced story relationships",
        )

    doc = Document(BytesIO(data))
    check(len(doc.sections), 2, "section count")
    check(doc.settings.odd_and_even_pages_header_footer, True, "python-docx odd/even flag")
    for (role, variant), text in STORY_TEXT.items():
        name = role if variant == "default" else f"{variant}_page_{role}"
        first, inherited = (getattr(section, name) for section in doc.sections)
        check(
            (first.is_linked_to_previous, inherited.is_linked_to_previous),
            (False, True),
            f"{name} inheritance",
        )
        check(first.part is inherited.part, True, f"{name} shared physical part")
        check([p.text for p in inherited.paragraphs], [text], f"{name} effective text")
    for section in doc.sections:
        # Reading .paragraphs on a missing story would create it in python-docx.
        for footer in (section.first_page_footer, section.even_page_footer):
            check(footer.is_linked_to_previous, True, "no local variant footer")

    # Independent fixed-grid prediction: flat rows, no page-number restart,
    # and continuation of each role/slot independently from the prior section.
    effective = {}
    sheets = []
    for i, (section, local, paragraphs) in enumerate(zip(doc.sections, local_stories, BODY, strict=True)):
        check(section.different_first_page_header_footer, True, f"section {i} title page")
        geometry = tuple(getattr(section, name).twips for name, _, _ in PAGE_FIELDS)
        expected = (PAGES[0][0], FIRST_HEIGHT, *PAGES[0][2:]) if i == 0 else PAGES[1]
        check(geometry, expected, f"section {i} geometry")
        _, height, _, _, top, bottom, _, _, _ = geometry
        capacity = (height - top - bottom) * 64 // (20 * ROW_HEIGHT)
        effective.update(local)
        for start in range(0, len(paragraphs), capacity):
            page = len(sheets) + 1
            slot = "first" if start == 0 else "even" if page % 2 == 0 else "default"
            sheets.append((
                i, paragraphs[start:start + capacity],
                effective.get(("header", slot)), effective.get(("footer", slot)),
            ))
    check(
        sheets,
        [
            (0, ("Row 1", "Row 2", "Row 3"), "First", None),
            (0, ("Row 4", "Row 5", "Row 6"), "Even", None),
            (0, ("Row 7",), "Alpha Delta", "Footer"),
            (1, ("Row 8", "Row 9"), "First", None),
        ],
        "independent four-sheet story prediction",
    )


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
    print("Fixture OK: relationship-selected settings, inherited slots, First / Even / Default / First, reproducible ZIP")


if __name__ == "__main__":
    main()
