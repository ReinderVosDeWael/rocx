"""Generate owner-local header or footer links that reuse the same lexical r:id."""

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

from generate_default_page_stories import generate as stories
from generate_direct_hyperlinks import REL
from generate_keep_next import W, deterministic_docx

MODES = ("plain", "local", "inherited", "non-http")
TEXT = "Alpha Delta"


def targets(mode, role):
    urls = tuple(f"https://example.invalid/{which}-{role}" for which in ("first", "local"))
    if mode == "non-http":
        return urls[0], "mailto:owner@example.invalid"
    if mode == "inherited":
        return (urls[0], urls[0])
    return urls


def generate(mode, role="header"):
    doc = Document(BytesIO(stories()))
    doc.core_properties.title = f"External hyperlinks scoped to {role} owners (#48, #51)"
    first, last = doc.sections
    first_story, last_story = (getattr(section, role) for section in (first, last))
    if role == "footer":
        first_story.paragraphs[0].runs[0].text = TEXT
    if mode != "inherited":
        last_story.is_linked_to_previous = False
        p = last_story.paragraphs[0]
        if p._p.pPr is not None:
            p._p.remove(p._p.pPr)
        p.add_run(TEXT)
    if mode != "plain":
        owners = [first_story] if mode == "inherited" else [first_story, last_story]
        for owner, target in zip(owners, targets(mode, role)):
            p = owner.paragraphs[0]
            run, = p.runs
            link = OxmlElement("w:hyperlink")
            link.set(qn("r:id"), owner.part.relate_to(target, RT.HYPERLINK, is_external=True))
            link.append(run._r)
            p._p.append(link)
    return deterministic_docx(doc)


def verify(data, mode, role):
    first, last = Document(BytesIO(data)).sections
    first_story, last_story = (getattr(section, role) for section in (first, last))
    assert last_story.is_linked_to_previous is (mode == "inherited")
    assert (first_story.part.partname == last_story.part.partname) is (mode == "inherited")
    for owner, target in zip((first_story, last_story), targets(mode, role)):
        p, = owner.paragraphs
        assert p.text == TEXT
        if mode != "plain":
            link, = p.hyperlinks
            assert link.url == target
            part = owner.part.partname.lstrip("/")
            rels_path = join(dirname(part), "_rels", basename(part) + ".rels")
            with ZipFile(BytesIO(data)) as package:
                tree = ET.fromstring(package.read(part))
                link_node, = tree.iter(f"{W}hyperlink")
                assert link_node.get(qn("r:id")) == "rId1"
                rels = ET.fromstring(package.read(rels_path))
                item, = rels.findall(f"{REL}Relationship[@Id='rId1']")
                assert (item.get("Type"), item.get("TargetMode"), item.get("Target")) == (
                    RT.HYPERLINK, "External", target,
                )
        else:
            assert not p.hyperlinks


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    parser.add_argument("--owner", choices=("header", "footer"), default="header")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode, args.owner)
        verify(data, mode, args.owner)
        path = Path(__file__).with_name(f"physical-{args.owner}-links-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print(f"Default {args.owner}s retain relationship-local rId1 identities.")
