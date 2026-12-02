"""Generate and independently read back the guarded decimal tab fixtures."""
import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.enum.text import WD_TAB_ALIGNMENT, WD_TAB_LEADER
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_keep_next import base_document, deterministic_docx

TEXT = "A\t12.3\nB\t4.56"
CASES = {
    "": (WD_TAB_ALIGNMENT.RIGHT, ".", TEXT),
    "-decimal": (WD_TAB_ALIGNMENT.DECIMAL, ".", TEXT),
    "-comma": (WD_TAB_ALIGNMENT.DECIMAL, ",", TEXT),
    "-invalid-field": (WD_TAB_ALIGNMENT.DECIMAL, ".", TEXT.replace("12.3", "1234")),
}


def generate(alignment, separator, text):
    doc = base_document("Guarded decimal tabs (#46)")
    setting = doc.settings.element.find(qn("w:decimalSymbol"))
    assert setting is not None
    setting.set(qn("w:val"), separator)
    paragraph = doc.add_paragraph(text)
    stops = paragraph.paragraph_format.tab_stops
    stops.add_tab_stop(Twips(800), alignment)
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify():
    fixtures = {suffix: generate(*case) for suffix, case in CASES.items()}
    for suffix, (alignment, separator, text) in CASES.items():
        doc = Document(BytesIO(fixtures[suffix]))
        assert [p.text for p in doc.paragraphs] == [text, "After"]
        assert [(t.position.twips, t.alignment, t.leader)
                for t in doc.paragraphs[0].paragraph_format.tab_stops] == [
            (800, alignment, WD_TAB_LEADER.SPACES),
        ]
        assert doc.settings.element.find(qn("w:decimalSymbol")).get(qn("w:val")) == separator
    main = "word/document.xml"
    settings = "word/settings.xml"
    with ZipFile(BytesIO(fixtures["-decimal"])) as original:
        assert original.testzip() is None
        assert original.read(main).count(b"<w:tab/>") == 2
        assert original.read(main).count(b"<w:br/>") == 1
        for suffix, part, before, after in (
            ("", main, b'w:val="decimal"', b'w:val="right"'),
            ("-comma", settings, b'<w:decimalSymbol w:val="."', b'<w:decimalSymbol w:val=","'),
            ("-invalid-field", main, b'>12.3<', b'>1234<'),
        ):
            with ZipFile(BytesIO(fixtures[suffix])) as other:
                assert other.testzip() is None
                assert original.namelist() == other.namelist()
                assert {name for name in original.namelist()
                        if original.read(name) != other.read(name)} == {part}
                assert original.read(part).replace(before, after, 1) == other.read(part)
    return fixtures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for suffix, data in verify().items():
        path = Path(__file__).with_name(f"physical-tab-decimal-witness{suffix}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Fixtures OK: only the first alignment, decimal symbol, or field text changes")
