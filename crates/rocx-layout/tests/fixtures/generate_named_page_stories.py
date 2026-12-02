"""Create named body faces and primary-face margin stories without rocx."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.enum.section import WD_HEADER_FOOTER
from docx.shared import RGBColor

from generate_direct_faces import ALTERNATE, PRIMARY
from generate_keep_next import deterministic_docx
from generate_variant_page_stories import generate as generate_variants

FIXTURES = Path(__file__).parent


def generate(dormant_alternate):
    doc = Document(BytesIO(generate_variants()))
    doc.core_properties.title = "Named body faces with primary margin stories"
    first, last = doc.sections
    doc.styles["Normal"].font.name = PRIMARY
    doc.paragraphs[0].runs[0].font.name = ALTERNATE
    first.first_page_header.paragraphs[0].runs[0].text = doc.paragraphs[0].text
    for variant, text in [("first", "First foot"), ("even", "Even foot")]:
        footer = getattr(first, f"{variant}_page_footer")
        p = footer.paragraphs[0]
        p._p.remove(p._p.pPr)  # Remove the unsupported stock Footer style.
        run = p.add_run(text)
        run.font.name = (
            ALTERNATE if dormant_alternate and variant == "first" else PRIMARY
        )
        run.font.color.rgb = RGBColor(23, 87, 142)
    shared = first._sectPr.get_footerReference(WD_HEADER_FOOTER.EVEN_PAGE).rId
    last._sectPr.add_footerReference(WD_HEADER_FOOTER.FIRST_PAGE, shared)
    last._sectPr.add_footerReference(WD_HEADER_FOOTER.EVEN_PAGE, shared)
    if dormant_alternate:
        first.different_first_page_header_footer = False
    return deterministic_docx(doc)


def verify(data, dormant_alternate):
    doc = Document(BytesIO(data))
    first, last = doc.sections
    assert doc.styles["Normal"].font.name == PRIMARY
    assert doc.paragraphs[0].runs[0].font.name == ALTERNATE
    assert doc.settings.odd_and_even_pages_header_footer
    assert first.different_first_page_header_footer is not dormant_alternate
    assert last.different_first_page_header_footer
    assert first.first_page_header.paragraphs[0].text == doc.paragraphs[0].text
    assert last.first_page_header.is_linked_to_previous
    names = ("footer", "first_page_footer", "even_page_footer")
    assert len({getattr(first, name).part.partname for name in names}) == 3
    assert last.first_page_footer.part is last.even_page_footer.part is first.even_page_footer.part
    assert last.footer.is_linked_to_previous
    run = first.first_page_footer.paragraphs[0].runs[0]
    assert run.text == "First foot"
    assert run.font.name == (ALTERNATE if dormant_alternate else PRIMARY)
    assert run.font.color.rgb == RGBColor(23, 87, 142)
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for dormant in (False, True):
        suffix = "-dormant-alternate" if dormant else ""
        fixture = FIXTURES / f"physical-named-page-stories{suffix}.docx"
        data = generate(dormant)
        verify(data, dormant)
        if args.generate:
            fixture.write_bytes(data)
        else:
            assert fixture.read_bytes() == data, fixture
    print("Named story fixtures match independent python-docx generation and readback")
