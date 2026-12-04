"""Build locked REF cache controls with disagreeing live bookmark text."""

import argparse
from io import BytesIO
from pathlib import Path

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_direct_bookmarks import marker
from generate_keep_next import base_document, deterministic_docx

MODES = ("literal", "simple", "complex", "unresolved", "unlocked", "dirty", "switch")
SAVED = "Cached words"


def generate(mode):
    doc = base_document("Locked body REF cache controls (#52)")
    target = doc.add_paragraph()
    marker(target, "bookmarkStart", "7", "Destination")
    target.add_run("Live words")
    marker(target, "bookmarkEnd", "7")
    field = doc.add_paragraph("See ")
    instruction = "REF Missing" if mode == "unresolved" else "REF Destination"
    if mode == "switch":
        instruction += " \\h"
    if mode == "literal":
        field.add_run(SAVED)
    else:
        def flags(node):
            node.set(qn("w:fldLock"), "0" if mode == "unlocked" else "1")
            node.set(qn("w:dirty"), "1" if mode == "dirty" else "0")

        if mode == "complex":
            def add_marker(kind):
                node = OxmlElement("w:fldChar")
                node.set(qn("w:fldCharType"), kind)
                if kind == "begin":
                    flags(node)
                field.add_run()._r.append(node)

            add_marker("begin")
            code = OxmlElement("w:instrText")
            code.set(qn("xml:space"), "preserve")
            code.text = f" {instruction} "
            field.add_run()._r.append(code)
            add_marker("separate")
            field.add_run(SAVED)
            add_marker("end")
        else:
            cached = OxmlElement("w:fldSimple")
            cached.set(qn("w:instr"), f" {instruction} ")
            flags(cached)
            cached.append(field.add_run(SAVED)._r)
            field._p.append(cached)
    field.add_run(" now")
    doc.add_paragraph("After")
    data = deterministic_docx(doc)
    dest, stored, neighbor = Document(BytesIO(data)).paragraphs
    assert (dest.text, neighbor.text) == ("Live words", "After")
    assert "".join(stored._p.xpath(".//w:t/text()")) == "See Cached words now"
    if mode == "complex":
        assert stored._p.xpath("./w:r/w:instrText/text()") == [f" {instruction} "]
        assert stored._p.xpath("./w:r/w:fldChar/@w:fldLock") == ["1"]
    elif mode != "literal":
        assert stored._p.xpath("./w:fldSimple/@w:instr") == [f" {instruction} "]
        assert stored._p.xpath("./w:fldSimple/@w:fldLock") == ["0" if mode == "unlocked" else "1"]
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode in MODES:
        data = generate(mode)
        path = Path(__file__).with_name(f"physical-locked-ref-{mode}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Locked REF fixtures reproduce without deriving saved text from a bookmark.")
