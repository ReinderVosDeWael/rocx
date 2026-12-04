"""Independently create first/even story links with physical-part-local IDs."""

import argparse
from io import BytesIO
from pathlib import Path
from posixpath import basename, dirname, join
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_direct_hyperlinks import REL
from generate_keep_next import deterministic_docx
from generate_variant_page_stories import generate as variants

MODES = ("plain", "linked", "non-http")
SLOTS = ("first", "even")
ROLES = ("header", "footer")


def target(mode, index, role, slot):
    if mode == "non-http" and (index, role, slot) == (0, "footer", "even"):
        return "mailto:variant@example.invalid"
    return f"https://example.invalid/{index}-{slot}-{role}"


def generate(mode):
    doc = Document(BytesIO(variants()))
    doc.core_properties.title = "First and even story links (#48, #51)"
    for index, section in enumerate(doc.sections):
        for role in ROLES:
            for slot in SLOTS:
                story = getattr(section, f"{slot}_page_{role}")
                # Section two inherits both even bands and the first footer.
                if index == 1 and (role, slot) != ("header", "first"):
                    continue
                story.is_linked_to_previous = False
                (p,) = story.paragraphs
                p._p.clear()
                run = p.add_run(f"{slot.title()} {role}")
                if mode != "plain":
                    link = OxmlElement("w:hyperlink")
                    rel = story.part.relate_to(target(mode, index, role, slot), RT.HYPERLINK, is_external=True)
                    assert rel == "rId1"
                    link.set(qn("r:id"), rel)
                    link.append(run._r)
                    p._p.append(link)
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    with ZipFile(BytesIO(data)) as package:
        for index, section in enumerate(doc.sections):
            for role in ROLES:
                for slot in SLOTS:
                    story = getattr(section, f"{slot}_page_{role}")
                    inherited = index == 1 and (role, slot) != ("header", "first")
                    assert story.is_linked_to_previous == inherited
                    (p,) = story.paragraphs
                    assert p.text == f"{slot.title()} {role}"
                    if mode == "plain":
                        assert not p.hyperlinks
                        continue
                    (link,) = p.hyperlinks
                    assert link.url == target(mode, 0 if inherited else index, role, slot)
                    assert link._element.get(qn("r:id")) == "rId1"
                    owner = story.part.partname.lstrip("/")
                    part = join(dirname(owner), "_rels", basename(owner) + ".rels")
                    rels = ET.fromstring(package.read(part))
                    (rel,) = rels.findall(f"{REL}Relationship[@Id='rId1']")
                    assert (rel.get("Type"), rel.get("TargetMode"), rel.get("Target")) == (
                        RT.HYPERLINK, "External", link.url,
                    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-variant-story-links-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("First and even story link controls reproduce with owner-local rId1 identities.")
