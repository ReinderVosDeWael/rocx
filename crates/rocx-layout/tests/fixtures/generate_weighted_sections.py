"""Independent NextPage witness with a weighted table in the first section."""

import argparse
from io import BytesIO
from pathlib import Path

from docx import Document
from docx.enum.section import WD_SECTION_START
from docx.shared import Twips

from generate_keep_next import deterministic_docx
from generate_weight_pair_cells import generate as weighted

PATH = Path(__file__).with_name("physical-weight-cell-next-page.docx")


def generate():
    doc = Document(BytesIO(weighted("1", centered=True, look=True, margins="inherited")))
    tail = doc.paragraphs[-1]._p
    second = doc.add_section(WD_SECTION_START.NEW_PAGE)
    doc.paragraphs[-1]._p.addnext(tail)
    second.page_width = Twips(3300)
    data = deterministic_docx(doc)
    reopened = Document(BytesIO(data))
    assert [paragraph.text for paragraph in reopened.paragraphs] == ["Before", "", "After"]
    assert [section.page_width.twips for section in reopened.sections] == [3000, 3300]
    assert reopened.sections[1].start_type == WD_SECTION_START.NEW_PAGE
    assert reopened.tables[0].cell(0, 0).paragraphs[0].runs[1].bold
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    data = generate()
    if args.generate:
        PATH.write_bytes(data)
    assert PATH.read_bytes() == data, PATH
    print("Weighted NextPage fixture reproduces.")
