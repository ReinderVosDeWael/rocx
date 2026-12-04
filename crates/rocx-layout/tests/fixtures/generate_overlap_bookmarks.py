"""Generate cross-ordered and nested bookmark endpoints inside one paragraph."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.shared import Twips

from generate_bookmark_links import append_link
from generate_direct_bookmarks import MAIN, marker
from generate_keep_next import base_document, deterministic_docx


def generate(mode):
    doc = base_document("Overlapping same-paragraph bookmark ranges (#51)")
    doc.sections[0].page_height = Twips(800)
    source = doc.add_paragraph()
    for name, label in (("First", "One"), ("Second", "Two")):
        if mode == "plain":
            source.add_run(label)
        else:
            append_link(source, name, label)
        if name == "First":
            source.add_run(" ")
    target = doc.add_paragraph("A")
    if mode != "plain":
        marker(target, "bookmarkStart", "7", "First")
    target.add_run("B")
    if mode != "plain":
        marker(target, "bookmarkStart", "8", "Second")
    target.add_run("C")
    if mode != "plain":
        marker(target, "bookmarkEnd", "8" if mode == "nested" else "7")
    target.add_run("D")
    if mode != "plain":
        marker(target, "bookmarkEnd", "7" if mode == "nested" else "8")
    target.add_run("E")
    doc.add_paragraph("After")
    payload = deterministic_docx(doc)
    assert [p.text for p in Document(BytesIO(payload)).paragraphs] == ["One Two", "ABCDE", "After"]
    return payload


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    samples = {mode: generate(mode) for mode in ("overlap", "nested", "plain")}
    with ZipFile(BytesIO(samples["overlap"])) as a, ZipFile(BytesIO(samples["nested"])) as b:
        assert a.namelist() == b.namelist()
        assert [part for part in a.namelist() if a.read(part) != b.read(part)] == [MAIN]
        assert a.read(MAIN).replace(
            b'<w:bookmarkEnd w:id="7"/>', b'<w:bookmarkEnd w:id="X"/>'
        ).replace(b'<w:bookmarkEnd w:id="8"/>', b'<w:bookmarkEnd w:id="7"/>').replace(
            b'<w:bookmarkEnd w:id="X"/>', b'<w:bookmarkEnd w:id="8"/>'
        ) == b.read(MAIN)
    for mode, data in samples.items():
        path = Path(__file__).with_name(f"physical-bookmarks-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Overlap and nested bookmark packages reproduce; only the end IDs swap.")
