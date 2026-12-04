"""Generate crossing body comment anchors with plain and rich story controls."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn

from generate_direct_bookmarks import MAIN, W
from generate_inline_bmp import rewrite
from generate_keep_next import base_document, deterministic_docx

COMMENTS = "word/comments.xml"
ROLE = f"{W}id"


def generate(mode):
    doc = base_document("Physical comment range controls (#51)")
    body = doc.add_paragraph()
    _, b, c, d, _ = [body.add_run(letter) for letter in "ABCDE"]
    doc.add_paragraph("After")
    if mode != "plain":
        first = doc.add_comment([b, c], "First note", "Editor", "ED")
        second = doc.add_comment(
            [c, d], "Second note", "Reviewer" if mode == "metadata" else "Editor",
            "RV" if mode == "metadata" else "ED",
        )
        for comment in (first, second):
            comment._element.set(qn("w:date"), "2000-01-01T00:00:00Z")
        if mode in ("rich", "metadata"):
            more = first.add_paragraph("Additional ")
            more.add_run("emphasis").bold = True
            more.add_run().add_break()
            more.add_run("Next line")
    return deterministic_docx(doc)


def verify(samples):
    by_mode = {}
    for mode, data in samples.items():
        doc = Document(BytesIO(data))
        assert [p.text for p in doc.paragraphs] == ["ABCDE", "After"]
        with ZipFile(BytesIO(data)) as package:
            assert package.testzip() is None
            by_mode[mode] = {name: package.read(name) for name in package.namelist()}
        if mode == "plain":
            assert COMMENTS not in by_mode[mode]
            continue
        para = ET.fromstring(by_mode[mode][MAIN]).find(f"{W}body/{W}p")
        offset, markers = 0, []
        for child in para:
            if child.tag == f"{W}commentRangeStart":
                markers.append(("start", child.get(ROLE), offset))
            if child.tag == f"{W}commentRangeEnd":
                markers.append(("end", child.get(ROLE), offset))
            if (ref := child.find(f"{W}commentReference")) is not None:
                markers.append(("ref", ref.get(ROLE), offset))
            offset += sum(len(t.text or "") for t in child.findall(f"{W}t"))
        assert markers == [
            ("start", "0", 1), ("start", "1", 2), ("end", "0", 3),
            ("ref", "0", 3), ("end", "1", 4), ("ref", "1", 4),
        ]
        first, second = doc.comments.get(0), doc.comments.get(1)
        expected = ["First note"]
        if mode != "simple":
            expected.append("Additional emphasis\nNext line")
            assert first.paragraphs[1].runs[1].bold is True
        assert [p.text for p in first.paragraphs] == expected
        assert second.text == "Second note"
        assert second.author == ("Reviewer" if mode == "metadata" else "Editor")
    for before, after in (("simple", "rich"), ("rich", "metadata")):
        a, b = by_mode[before], by_mode[after]
        assert a.keys() == b.keys()
        assert [key for key in a if a[key] != b[key]] == [COMMENTS]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    samples = {mode: generate(mode) for mode in ("plain", "simple", "rich", "metadata")}
    verify(samples)
    simple = samples["simple"]
    samples["bad-reference"] = rewrite(simple, MAIN, lambda xml: xml.replace(
        b'<w:commentReference w:id="1"/>', b'<w:commentReference w:id="7"/>',
    ))
    samples["cluster"] = rewrite(simple, MAIN, lambda xml: xml.replace(
        b"<w:t>A</w:t>", b"<w:t>o</w:t>",
    ).replace(
        b"<w:t>B</w:t>", b"<w:t>f</w:t>",
    ).replace(
        b"<w:t>C</w:t>", b"<w:t>f</w:t>",
    ).replace(
        b"<w:t>D</w:t>", b"<w:t>i</w:t>",
    ).replace(
        b"<w:t>E</w:t>", b"<w:t>ce</w:t>",
    ))
    for mode, byte_content in samples.items():
        path = Path(__file__).with_name(f"physical-comment-ranges-{mode}.docx")
        if args.generate:
            path.write_bytes(byte_content)
        elif path.read_bytes() != byte_content:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Comment controls reproduce; story content and metadata variants change only comments.xml.")
