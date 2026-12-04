"""Compose a weighted table with Book-face first/even margin stories."""

import argparse
from io import BytesIO
from pathlib import Path

from docx import Document
from docx.shared import Pt

from generate_keep_next import deterministic_docx
from generate_weighted_sections import generate as sections

HERE = Path(__file__).resolve().parent


def generate(wrong_face):
    doc = Document(BytesIO(sections()))
    first, second = doc.sections
    for section in (first, second):
        section.page_height = Pt(160)
        section.top_margin = section.bottom_margin = Pt(30)
        section.header_distance = section.footer_distance = Pt(5)
    first.different_first_page_header_footer = True
    doc.settings.odd_and_even_pages_header_footer = True
    for name, text in (("header", "Default head"), ("footer", "Default foot"),
                       ("first_page_header", "First head"), ("first_page_footer", "First foot"),
                       ("even_page_header", "Even head"), ("even_page_footer", "Even foot")):
        part = getattr(first, name)
        placeholder = part.paragraphs[0]._p
        p = part.add_paragraph(text)
        placeholder.getparent().remove(placeholder)
        if wrong_face and name == "even_page_header":
            p.runs[0].font.name = "Unpinned"
    data = deterministic_docx(doc)
    reopened = Document(BytesIO(data))
    assert reopened.sections[0].first_page_header.paragraphs[0].text == "First head"
    assert reopened.sections[1].even_page_header.is_linked_to_previous
    assert reopened.settings.odd_and_even_pages_header_footer
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode, wrong in (("stories", False), ("stories-wrong-face", True)):
        path = HERE / f"physical-weight-cell-{mode}.docx"
        data = generate(wrong)
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data, path
    print("Weighted margin story fixtures reproduce.")
