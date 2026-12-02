"""Generate a printable-ASCII size control and script-routing negatives."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.enum.style import WD_STYLE_TYPE
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt

VARIANTS = ("control", "defaults", "style", "non-ascii-body", "non-ascii-dormant", "forced")


def generate(variant):
    from generate_keep_next import deterministic_docx
    from generate_named_page_stories import generate as named_stories

    doc = Document(BytesIO(named_stories(False)))
    doc.core_properties.title = "Inherited complex-script size in named printable ASCII"
    first = doc.sections[0]
    normal = doc.styles["Normal"]
    leaf = doc.styles.add_style("StoryLeaf", WD_STYLE_TYPE.PARAGRAPH)
    leaf.base_style = normal
    first.first_page_footer.paragraphs[0].style = leaf
    # Exercise empty body and margin row metrics as well as the direct Latin
    # size on the alternate body face.
    doc.paragraphs[1].clear()
    first.header.add_paragraph()
    doc.paragraphs[0].runs[0].font.size = Pt(11)
    if variant in ("defaults", "non-ascii-body", "forced"):
        props = doc.styles.element.find("/".join(map(qn, (
            "w:docDefaults", "w:rPrDefault", "w:rPr",
        ))))
    elif variant in ("style", "non-ascii-dormant"):
        props = normal.element.get_or_add_rPr()
    else:
        props = None
    if props is not None:
        size = OxmlElement("w:szCs")
        size.set(qn("w:val"), "90")
        props.append(size)
    if variant == "non-ascii-body":
        doc.paragraphs[0].runs[0].text = "א"
    elif variant == "non-ascii-dormant":
        # The second section aliases the even footer to its first slot, so
        # disabling the first slot here makes footer2 permanently dormant.
        first.different_first_page_header_footer = False
        first.first_page_footer.paragraphs[0].runs[0].text = "א"
    elif variant == "forced":
        first.even_page_header.paragraphs[0].runs[0]._r.get_or_add_rPr().append(OxmlElement("w:cs"))
    return deterministic_docx(doc)


def verify(data, control, variant, preview=None):
    doc = Document(BytesIO(data))
    first, last = doc.sections
    assert doc.paragraphs[0].runs[0].font.size.pt == 11
    assert doc.paragraphs[0].text == ("א" if variant == "non-ascii-body" else "Row 1")
    assert doc.paragraphs[1].text == ""
    assert len(first.header.paragraphs) == 2 and first.header.paragraphs[1].text == ""
    assert last.first_page_header.is_linked_to_previous
    assert first.first_page_footer.paragraphs[0].style.base_style.style_id == "Normal"
    assert first.different_first_page_header_footer is (variant != "non-ascii-dormant")
    assert first.first_page_footer.paragraphs[0].text == (
        "א" if variant == "non-ascii-dormant" else "First foot"
    )
    style_size = doc.styles["Normal"].element.find(f"{qn('w:rPr')}/{qn('w:szCs')}")
    default_size = doc.styles.element.find("/".join(map(qn, (
        "w:docDefaults", "w:rPrDefault", "w:rPr", "w:szCs",
    ))))
    size = style_size if variant in ("style", "non-ascii-dormant") else default_size
    if variant == "control":
        assert size is None
    else:
        assert size.get(qn("w:val")) == "90"
    force = first.even_page_header.paragraphs[0].runs[0]._r.find(f"{qn('w:rPr')}/{qn('w:cs')}")
    assert (force is not None) is (variant == "forced")
    if variant in ("defaults", "style"):
        assert changed_parts(control, data) == {"word/styles.xml"}
    if preview is not None:
        before, after = doc.paragraphs[8].text, Document(BytesIO(preview)).paragraphs[8].text
        assert after == before[:2] + "!" + before[2:]
        assert changed_parts(data, preview) == {"word/document.xml"}


def changed_parts(before, after):
    with ZipFile(BytesIO(before)) as a, ZipFile(BytesIO(after)) as b:
        assert a.namelist() == b.namelist()
        return {part for part in a.namelist() if a.read(part) != b.read(part)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    control = generate("control")
    for name in VARIANTS:
        path = Path(__file__).with_name(f"physical-named-script-size-{name}.docx")
        data = generate(name)
        verify(data, control, name)
        if args.generate:
            path.write_bytes(data)
        else:
            assert data == path.read_bytes(), path
    print("Named script-size fixtures match independent python-docx generation and readback")
