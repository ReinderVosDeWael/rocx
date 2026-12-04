"""Qualify independent generated numbers in repeated default margin stories."""

import argparse
from io import BytesIO
from pathlib import Path

from docx import Document

from generate_decimal_lists import add
from generate_default_page_stories import generate as generate_stories
from generate_keep_next import deterministic_docx
from generate_numbered_table_cells import add_reference

PATH = Path(__file__).with_name("physical-numbered-margin-story.docx")


def generate():
    doc = Document(BytesIO(generate_stories()))
    catalog = doc.part.numbering_part.element
    for child in list(catalog):
        catalog.remove(child)
    abstract = add(catalog, "abstractNum", abstractNumId=0)
    add(abstract, "multiLevelType", val="singleLevel")
    level = add(abstract, "lvl", ilvl=0)
    for field, value in (("start", 4), ("numFmt", "decimal"), ("suff", "tab"),
                         ("lvlText", "%1."), ("lvlJc", "left")):
        add(level, field, val=value)
    props = add(level, "pPr")
    add(add(props, "tabs"), "tab", val="num", pos=280)
    add(props, "ind", left=280, hanging=280)
    add(add(catalog, "num", numId=7), "abstractNumId", val=0)
    story = doc.sections[0].header
    first = story.paragraphs[0]
    first.text = "Header"
    second = story.add_paragraph("Next")
    for paragraph in (doc.paragraphs[0], doc.paragraphs[-1], first, second, doc.sections[0].footer.paragraphs[0]):
        add_reference(paragraph, 7)
    data = deterministic_docx(doc)
    reopened = Document(BytesIO(data))
    assert reopened.sections[1].header.is_linked_to_previous
    assert [p.text for p in reopened.sections[1].header.paragraphs] == ["Header", "Next"]
    assert [p._p.pPr.numPr.numId.val for p in reopened.sections[1].header.paragraphs] == [7, 7]
    assert reopened.sections[1].footer.paragraphs[0]._p.pPr.numPr.numId.val == 7
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    data = generate()
    if args.generate:
        PATH.write_bytes(data)
    elif PATH.read_bytes() != data:
        parser.exit(1, f"{PATH.name} differs from independent regeneration")
    print("Numbered margin stories reproduce.")
