"""Independent kept weighted table plus two ordinary header paragraphs."""

import argparse
from io import BytesIO
from zipfile import ZipFile

from docx import Document
from docx.shared import Pt

from generate_keep_next import deterministic_docx
from generate_weight_pair_cells import DIR, generate as weighted, node


def generate(mode):
    doc = Document(BytesIO(weighted("1", centered=True, look=True, margins="inherited")))
    section = doc.sections[0]
    section.page_height = Pt(230)
    section.top_margin = Pt(52 if mode == "narrow" else 65)
    section.bottom_margin = Pt(65)
    section.header_distance = section.footer_distance = Pt(5)
    owner = section.footer if mode == "footer" else section.header
    placeholder = owner.paragraphs[0]._p
    owner.add_paragraph("First head")
    owner.add_paragraph("Second head")
    placeholder.getparent().remove(placeholder)
    if mode != "plain":
        defaults = doc.styles.element.xpath("./w:docDefaults")[0]
        para, props = node("pPrDefault"), node("pPr")
        props.append(node("spacing", after="200", line="276", lineRule="auto"))
        para.append(props)
        defaults.append(para)
    return deterministic_docx(doc)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    controls = {name: generate(name) for name in ("plain", "spaced", "narrow", "footer")}
    with ZipFile(BytesIO(controls["plain"])) as a, ZipFile(BytesIO(controls["spaced"])) as b:
        assert a.namelist() == b.namelist()
        assert [n for n in a.namelist() if a.read(n) != b.read(n)] == ["word/styles.xml"]
    for name, data in controls.items():
        path = DIR / f"physical-weight-cell-header-spacing-{name}.docx"
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data, path
