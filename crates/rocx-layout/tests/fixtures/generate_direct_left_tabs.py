"""Generate two explicit left-tab fixtures differing only in stop position."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.enum.text import WD_TAB_ALIGNMENT, WD_TAB_LEADER
from docx.shared import Twips

from generate_keep_next import base_document, deterministic_docx

FIXTURES = {
    "physical-direct-left-tabs.docx": 400,
    "physical-direct-left-tabs-alt.docx": 500,
}


def generate(position):
    doc = base_document("Explicit left tab stops (#140)")
    paragraph = doc.add_paragraph("A\tB\nC\tD")
    paragraph.paragraph_format.tab_stops.add_tab_stop(Twips(position), WD_TAB_ALIGNMENT.LEFT)
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify():
    fixtures = {name: generate(position) for name, position in FIXTURES.items()}
    for name, position in FIXTURES.items():
        doc = Document(BytesIO(fixtures[name]))
        assert [p.text for p in doc.paragraphs] == ["A\tB\nC\tD", "After"]
        stop, = doc.paragraphs[0].paragraph_format.tab_stops
        assert stop.position.twips == position
        assert stop.alignment == WD_TAB_ALIGNMENT.LEFT
        assert stop.leader == WD_TAB_LEADER.SPACES
    original, alternate = fixtures.values()
    main = "word/document.xml"
    with ZipFile(BytesIO(original)) as old, ZipFile(BytesIO(alternate)) as new:
        assert old.namelist() == new.namelist()
        assert {part for part in old.namelist() if old.read(part) != new.read(part)} == {main}
        assert old.read(main).count(b"<w:tab/>") == 2
        assert old.read(main).replace(b'w:pos="400"', b'w:pos="500"', 1) == new.read(main)
    return fixtures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for name, data in verify().items():
        fixture = Path(__file__).with_name(name)
        if args.generate:
            fixture.write_bytes(data)
        elif fixture.read_bytes() != data:
            parser.exit(1, f"{name} differs from independent regeneration\n")
    print("Fixtures OK: the direct left tab position is the only change")
