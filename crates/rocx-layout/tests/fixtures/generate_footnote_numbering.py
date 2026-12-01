"""Generate settings-only revisions of an independent footnote fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_direct_footnotes import add_reference, attach_notes
from generate_keep_next import base_document, deterministic_docx


VARIANTS = {
    "decimal": ("decimal", 7, "continuous"),
    "lower-roman": ("lowerRoman", 7, None),
    "upper-roman": ("upperRoman", 7, None),
    "overflow": (None, 4294967295, None),
    "roman-range": ("upperRoman", 3999, None),
    "wide-marker": (None, 4294967294, None),
    "restart": (None, None, "eachPage"),
}


def generate(number_format, start, restart):
    doc = base_document("Authored footnote numbering (Forgejo #53)")
    doc.sections[0].page_height = Twips(1700)
    add_reference(doc.add_paragraph("One"), "9")
    add_reference(doc.add_paragraph("Two"), "2")
    doc.add_paragraph("After")
    attach_notes(doc, [("2", "Alpha A"), ("9", "Note")])

    props = OxmlElement("w:footnotePr")
    for tag, value in (("numFmt", number_format), ("numStart", start), ("numRestart", restart)):
        if value is not None:
            child = OxmlElement("w:" + tag)
            child.set(qn("w:val"), str(value))
            props.append(child)
    doc.settings.element.find(qn("w:compat")).addprevious(props)
    return deterministic_docx(doc)


def verify():
    fixtures = {name: generate(*values) for name, values in VARIANTS.items()}
    with ZipFile(BytesIO(fixtures["decimal"])) as baseline:
        for name, data in fixtures.items():
            doc = Document(BytesIO(data))
            assert [p.text for p in doc.paragraphs] == ["One", "Two", "After"]
            refs = doc._element.xpath("./w:body/w:p/w:r/w:footnoteReference")
            assert [ref.get(qn("w:id")) for ref in refs] == ["9", "2"]
            assert doc.part.part_related_by(RT.FOOTNOTES).partname == "/word/footnotes.xml"
            for tag, value in zip(("numFmt", "numStart", "numRestart"), VARIANTS[name], strict=True):
                nodes = doc.settings.element.xpath(f"./w:footnotePr/w:{tag}")
                assert [node.get(qn("w:val")) for node in nodes] == ([] if value is None else [str(value)])
            with ZipFile(BytesIO(data)) as revision:
                assert baseline.namelist() == revision.namelist()
                assert {
                    part for part in baseline.namelist() if baseline.read(part) != revision.read(part)
                } == (set() if name == "decimal" else {"word/settings.xml"})
    return fixtures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for name, data in verify().items():
        path = Path(__file__).with_name(f"physical-footnote-numbering-{name}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Fixtures OK: only authored footnote settings change")
