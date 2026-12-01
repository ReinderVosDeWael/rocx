"""Generate explicit center/right tab fixtures for the guarded layout profile."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.enum.text import WD_TAB_ALIGNMENT, WD_TAB_LEADER
from docx.shared import Twips

from generate_keep_next import base_document, deterministic_docx

TEXT = "A\tB\tCD\nC\tD\tAB"
CASES = {
    "physical-aligned-tabs.docx": (360, WD_TAB_ALIGNMENT.CENTER),
    "physical-aligned-tabs-alt.docx": (360, WD_TAB_ALIGNMENT.RIGHT),
    "physical-aligned-tabs-overlap.docx": (200, WD_TAB_ALIGNMENT.CENTER),
}


def generate(position, alignment):
    doc = base_document("Explicit center and right tabs (#46)")
    paragraph = doc.add_paragraph(TEXT)
    stops = paragraph.paragraph_format.tab_stops
    stops.add_tab_stop(Twips(position), alignment)
    stops.add_tab_stop(Twips(900), WD_TAB_ALIGNMENT.RIGHT)
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify():
    fixtures = {name: generate(*spec) for name, spec in CASES.items()}
    for name, (position, alignment) in CASES.items():
        doc = Document(BytesIO(fixtures[name]))
        assert [p.text for p in doc.paragraphs] == [TEXT, "After"]
        assert [(t.position.twips, t.alignment, t.leader)
                for t in doc.paragraphs[0].paragraph_format.tab_stops] == [
            (position, alignment, WD_TAB_LEADER.SPACES),
            (900, WD_TAB_ALIGNMENT.RIGHT, WD_TAB_LEADER.SPACES),
        ]
    original, alternate, overlap = fixtures.values()
    main = "word/document.xml"
    with ZipFile(BytesIO(original)) as old:
        assert old.read(main).count(b"<w:tab/>") == 4
        for other, before, after in (
            (alternate, b'w:val="center"', b'w:val="right"'),
            (overlap, b'w:pos="360"', b'w:pos="200"'),
        ):
            with ZipFile(BytesIO(other)) as new:
                assert old.namelist() == new.namelist()
                assert {part for part in old.namelist() if old.read(part) != new.read(part)} == {main}
                assert old.read(main).replace(before, after, 1) == new.read(main)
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
    print("Fixtures OK: only the first tab stop's alignment or position changes")
