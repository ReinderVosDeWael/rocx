"""Generate independent fixed-grid table alignment fixtures and check their differences."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.enum.table import WD_ROW_HEIGHT_RULE, WD_TABLE_ALIGNMENT
from docx.shared import Twips

from generate_fixed_grid_tables import CELL_TEXT, deterministic_docx, generate as rectangular_table


def generate(alignment, explicit_height=False):
    doc = Document(BytesIO(rectangular_table()))
    doc.core_properties.title = "Direct fixed-grid table alignment fixture (#50)"
    doc.sections[0].page_width = Twips(2241)
    doc.sections[0].right_margin = Twips(240)
    table, = doc.tables
    table.alignment = alignment
    if explicit_height:
        table.rows[1].height = Twips(700)
        table.rows[1].height_rule = WD_ROW_HEIGHT_RULE.AT_LEAST
    return deterministic_docx(doc)


def verify(data, alignment, explicit_height):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "After"]
    assert doc.sections[0].page_width.twips == 2241
    assert (doc.sections[0].left_margin.twips, doc.sections[0].right_margin.twips) == (200, 240)
    table, = doc.tables
    assert not table.autofit and table.alignment == alignment
    assert [c.width.twips for c in table.columns] == [800, 800]
    assert tuple(tuple(c.text for c in row.cells) for row in table.rows) == CELL_TEXT
    if explicit_height:
        assert table.rows[1].height.twips == 700
        assert table.rows[1].height_rule == WD_ROW_HEIGHT_RULE.AT_LEAST
    else:
        assert all(row.height is None for row in table.rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    left = generate(WD_TABLE_ALIGNMENT.LEFT)
    for name, alignment in (
        ("left", WD_TABLE_ALIGNMENT.LEFT),
        ("center", WD_TABLE_ALIGNMENT.CENTER),
        ("right", WD_TABLE_ALIGNMENT.RIGHT),
        ("height", WD_TABLE_ALIGNMENT.RIGHT),
    ):
        explicit_height = name == "height"
        data = generate(alignment, explicit_height)
        verify(data, alignment, explicit_height)
        with ZipFile(BytesIO(left)) as before, ZipFile(BytesIO(data)) as after:
            assert after.testzip() is None
            assert before.namelist() == after.namelist()
            assert [n for n in before.namelist() if before.read(n) != after.read(n)] == (
                [] if name == "left" else ["word/document.xml"]
            )
            main = after.read("word/document.xml")
            if explicit_height:
                main = main.replace(b'<w:trHeight w:val="700" w:hRule="atLeast"/>', b"")
            assert main.replace(
                f'<w:jc w:val="{alignment.name.lower()}"/>'.encode(), b'<w:jc w:val="left"/>'
            ) == before.read("word/document.xml")
        path = Path(__file__).with_name(f"physical-fixed-grid-align-{name}.docx")
        if args.generate:
            path.write_bytes(data)
        elif data != path.read_bytes():
            parser.exit(1, f"{path.name} differs from an independent regeneration\n")
    print("Fixtures OK: direct physical table alignment, with one explicit-height rejection control")
