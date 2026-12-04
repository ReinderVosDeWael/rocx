"""Generate owner-local header hyperlinks that reuse the same lexical r:id."""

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
URLS = ("https://example.invalid/first-header", "https://example.invalid/local-header")
TEXT = "Alpha Delta"


def targets(mode):
    if mode == "non-http":
        return URLS[0], "mailto:owner@example.invalid"
    if mode == "inherited":
        return (URLS[0], URLS[0])
    return URLS


def generate(mode):
    doc = Document(BytesIO(stories()))
    doc.core_properties.title = "External hyperlinks scoped to header owners (#48, #51)"
    first, last = doc.sections
    if mode != "inherited":
        last.header.is_linked_to_previous = False
        p = last.header.paragraphs[0]
        if p._p.pPr is not None:
            p._p.remove(p._p.pPr)
        p.add_run(TEXT)
    if mode != "plain":
        headers = [first.header] if mode == "inherited" else [first.header, last.header]
        for header, target in zip(headers, targets(mode)):
            p = header.paragraphs[0]
            run, = p.runs
            link = OxmlElement("w:hyperlink")
            link.set(qn("r:id"), header.part.relate_to(target, RT.HYPERLINK, is_external=True))
            link.append(run._r)
            p._p.append(link)
    return deterministic_docx(doc)


def verify(data, mode):
    first, last = Document(BytesIO(data)).sections
    assert last.header.is_linked_to_previous is (mode == "inherited")
    assert (first.header.part.partname == last.header.part.partname) is (mode == "inherited")
    for header, target in zip((first.header, last.header), targets(mode)):
        p, = header.paragraphs
        assert p.text == TEXT
        if mode != "plain":
            link, = p.hyperlinks
            assert link.url == target
            part = header.part.partname.lstrip("/")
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
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        path = Path(__file__).with_name(f"physical-header-links-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Default headers retain relationship-local rId1 identities.")
