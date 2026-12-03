"""Generate independent same-document bookmark-link fixtures with python-docx."""

import argparse
import re
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

if __package__:
    from .generate_direct_bookmarks import MAIN, W, marker
    from .generate_keep_next import base_document, deterministic_docx
else:
    from generate_direct_bookmarks import MAIN, W, marker
    from generate_keep_next import base_document, deterministic_docx

MODES = ("", "-plain", "-unresolved", "-cluster", "-point", "-point-cluster")


def append_link(paragraph, name, *texts):
    link = OxmlElement("w:hyperlink")
    link.set(qn("w:anchor"), name)
    for text in texts:
        link.append(paragraph.add_run(text)._r)
    paragraph._p.append(link)


def generate(mode):
    doc = base_document("Physical bookmark hyperlinks (#51)")
    doc.sections[0].page_height = Twips(800)
    if mode == "-cluster":
        source = doc.add_paragraph("o")
        append_link(source, "Destination", "ff")
        source.add_run("ice")
    else:
        source = doc.add_paragraph("A😀 ")
        name = "destination" if mode == "-unresolved" else "Destination"
        for fragments, following in [(("Alpha ", "Delta"), " "), (("now",), "")]:
            if mode == "-plain":
                for fragment in fragments:
                    source.add_run(fragment)
            else:
                append_link(source, name, *fragments)
            if following:
                source.add_run(following)
    target = doc.add_paragraph("of" if mode == "-point-cluster" else "Go")
    marker(target, "bookmarkStart", "7", "Destination")
    if not mode.startswith("-point"):
        target.add_run("Target")
    marker(target, "bookmarkEnd", "7")
    if mode == "-point-cluster":
        target.add_run("fice")
    else:
        if mode == "-point":
            target.add_run("Target")
        target.add_run(" here")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify_preview(source, edited):
    assert [p.text for p in Document(BytesIO(edited)).paragraphs] == [
        "A😀 Alpha Delta now", "GoTarget here", "Af!ter",
    ]
    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
        assert set(before.namelist()) == set(after.namelist())
        assert [path for path in before.namelist() if before.read(path) != after.read(path)] == [MAIN]
        original = before.read(MAIN)
        updated = after.read(MAIN)
        for tag, pattern in {
            "hyperlink": rb"<w:hyperlink\b.*?</w:hyperlink>",
            "bookmarkStart": rb"<w:bookmarkStart\b[^>]*/>",
            "bookmarkEnd": rb"<w:bookmarkEnd\b[^>]*/>",
        }.items():
            kept = re.findall(pattern, original)
            assert kept and kept == re.findall(pattern, updated), tag
        original_p = ET.fromstring(original).findall(f"{W}body/{W}p")
        updated_p = ET.fromstring(updated).findall(f"{W}body/{W}p")
        assert [ET.tostring(p) for p in original_p[:2]] == [
            ET.tostring(p) for p in updated_p[:2]
        ]


def verify_pair(source, plain):
    with ZipFile(BytesIO(source)) as marked, ZipFile(BytesIO(plain)) as unmarked:
        assert marked.namelist() == unmarked.namelist()
        for name in marked.namelist():
            if name != MAIN:
                assert marked.read(name) == unmarked.read(name), name
                continue
            root = ET.fromstring(marked.read(name))
            paragraph = root.find(f"{W}body/{W}p")
            links = paragraph.findall(f"{W}hyperlink")
            assert len(links) == 2
            for link in links:
                assert link.attrib == {f"{W}anchor": "Destination"}
                index = list(paragraph).index(link)
                paragraph.remove(link)
                for offset, child in enumerate(link):
                    paragraph.insert(index + offset, child)
            assert ET.tostring(root) == ET.tostring(ET.fromstring(unmarked.read(name)))


def verify_point(source, point):
    original, actual = [Document(BytesIO(data)) for data in (source, point)]
    assert [p.text for p in original.paragraphs] == [p.text for p in actual.paragraphs]
    with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(point)) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [MAIN]
        original_body, point_body = (ET.fromstring(z.read(MAIN)).find(f"{W}body") for z in (a, b))
        expected = original_body[1]
        end = expected.find(f"{W}bookmarkEnd")
        expected.remove(end)
        expected.insert(2, end)
        assert ET.tostring(original_body) == ET.tostring(point_body)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    parser.add_argument("--edited", type=Path)
    args = parser.parse_args()
    generated = {mode: generate(mode) for mode in MODES}
    verify_pair(generated[""], generated["-plain"])
    verify_point(generated[""], generated["-point"])
    for mode, data in generated.items():
        path = Path(__file__).with_name(f"physical-bookmark-link{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif data != path.read_bytes():
            parser.exit(1, f"{path.name}: bytes differ from independent regeneration\n")
    if args.edited:
        verify_preview(generated[""], args.edited.read_bytes())
    print("Bookmark-link fixture checks passed")
