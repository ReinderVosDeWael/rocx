"""Generate bookmark pairs crossing a paragraph and a physical sheet."""

import argparse
from io import BytesIO
from pathlib import Path

from docx import Document
from docx.shared import Twips

from generate_bookmark_links import append_link
from generate_direct_bookmarks import MAIN, marker
from generate_inline_bmp import rewrite
from generate_keep_next import base_document, deterministic_docx


def generate(marked):
    doc = base_document("Cross-paragraph bookmark destinations (#51)")
    doc.sections[0].page_height = Twips(800)
    links = doc.add_paragraph()
    for name, label in (("First", "One"), ("Second", "Two")):
        if marked:
            append_link(links, name, label)
        else:
            links.add_run(label)
        if name == "First":
            links.add_run(" ")
    first = doc.add_paragraph("A")
    if marked:
        marker(first, "bookmarkStart", "11", "First")
    first.add_run("B")
    if marked:
        marker(first, "bookmarkStart", "12", "Second")
    first.add_run("C")
    second = doc.add_paragraph("D")
    if marked:
        marker(second, "bookmarkEnd", "11")
    second.add_run("E")
    if marked:
        marker(second, "bookmarkEnd", "12")
    second.add_run("F")
    doc.add_paragraph("After")
    data = deterministic_docx(doc)
    checked = Document(BytesIO(data))
    assert [p.text for p in checked.paragraphs] == ["One Two", "ABC", "DEF", "After"]
    assert checked.sections[0].page_height.twips == 800
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    marked = generate(True)
    unmatched = rewrite(marked, MAIN, lambda body: body.replace(
        b'<w:bookmarkEnd w:id="12"/>', b'<w:bookmarkEnd w:id="19"/>'
    ))
    for suffix, data in {"": marked, "-plain": generate(False), "-unmatched": unmatched}.items():
        path = Path(__file__).with_name(f"physical-cross-bookmarks{suffix}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Cross-paragraph bookmark controls reproduce; the unmatched control changes one end ID.")
