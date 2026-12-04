"""Build periodic left-tab witnesses and same-pitch explicit-stop controls."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_keep_next import base_document, deterministic_docx

MAIN = "word/document.xml"
SETTINGS = "word/settings.xml"
PITCHES = (300, 480)
ROWS = ("A\tB\tC", "MMMM\tD", "After")


def generate(pitch, explicit):
    doc = base_document("Periodic left tab controls (#46)")
    doc.sections[0].page_height = Twips(1400)
    size = doc.settings.element.find(qn("w:defaultTabStop"))
    size.set(qn("w:val"), str(pitch))
    for text in ROWS:
        paragraph = doc.add_paragraph(text)
        if explicit and "\t" in text:
            for stop in range(pitch, 1201, pitch):
                paragraph.paragraph_format.tab_stops.add_tab_stop(Twips(stop))
    return deterministic_docx(doc)


def changed_parts(a, b):
    with ZipFile(BytesIO(a)) as first, ZipFile(BytesIO(b)) as second:
        assert first.namelist() == second.namelist()
        return {name for name in first.namelist() if first.read(name) != second.read(name)}


def verify(cases):
    assert changed_parts(cases[300, False], cases[480, False]) == {SETTINGS}
    for pitch in PITCHES:
        assert changed_parts(cases[pitch, False], cases[pitch, True]) == {MAIN}
        for explicit in (False, True):
            doc = Document(BytesIO(cases[pitch, explicit]))
            assert doc.settings.element.find(qn("w:defaultTabStop")).get(qn("w:val")) == str(pitch)
            assert tuple(p.text for p in doc.paragraphs) == ROWS
            for paragraph in doc.paragraphs:
                assert tuple(s.position.twips for s in paragraph.paragraph_format.tab_stops) == (
                    tuple(range(pitch, 1201, pitch)) if explicit and "\t" in paragraph.text else ()
                )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    fixtures = {
        (pitch, explicit): generate(pitch, explicit)
        for pitch in PITCHES for explicit in (False, True)
    }
    verify(fixtures)
    for (pitch, explicit), data in fixtures.items():
        suffix = "-explicit" if explicit else ""
        path = Path(__file__).with_name(f"physical-default-tabs-{pitch}{suffix}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from regeneration\n")
    print("Periodic tab controls reproduce; their only differences are settings or explicit stops.")
