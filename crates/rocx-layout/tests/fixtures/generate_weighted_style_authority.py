"""Independent inherited face and English controls in explicitly kept weighted rows."""

import argparse
from io import BytesIO
from zipfile import ZipFile

from docx import Document

from generate_keep_next import deterministic_docx
from generate_locked_minor_theme import STYLES, THEME, generate as themed
from generate_weight_pair_cells import DIR, node
from generate_weighted_spacing import generate as weighted


def generate():
    doc = Document(BytesIO(weighted(True)))
    defaults = doc.styles.element.xpath("./w:docDefaults/w:rPrDefault/w:rPr")[0]
    defaults.append(node("szCs", val="40"))
    defaults.append(node("lang", val="en-US", eastAsia="en-US", bidi="ar-SA"))
    literal = deterministic_docx(doc)
    matching = themed("DejaVu Sans", literal)
    different = themed("Cambria", literal)
    with ZipFile(BytesIO(literal)) as a, ZipFile(BytesIO(matching)) as b, ZipFile(BytesIO(different)) as c:
        assert a.namelist() == b.namelist() == c.namelist()
        assert {n for n in a.namelist() if a.read(n) != b.read(n)} == {STYLES, THEME}
        assert [n for n in b.namelist() if b.read(n) != c.read(n)] == [THEME]
    return literal, matching, different


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for case, data in zip(("english", "theme", "theme-wrong-face"), generate(), strict=True):
        path = DIR / f"physical-weight-cell-{case}.docx"
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data, path
