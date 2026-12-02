"""Generate a pair of independent DOCX files differing only in w:spacing/@w:line."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.text import WD_LINE_SPACING

from generate_keep_next import W, base_document, deterministic_docx


def generate(multiplier):
    doc = base_document("Direct automatic paragraph line spacing (#44)")
    doc.add_paragraph("Before")
    spaced = doc.add_paragraph("Alpha\nBeta")
    spaced.paragraph_format.line_spacing = multiplier
    doc.add_paragraph("After")
    data = deterministic_docx(doc)
    opened = Document(BytesIO(data))
    assert [p.text for p in opened.paragraphs] == ["Before", "Alpha\nBeta", "After"]
    spacing = opened.paragraphs[1].paragraph_format
    assert spacing.line_spacing_rule == (
        WD_LINE_SPACING.SINGLE if multiplier == 1 else WD_LINE_SPACING.MULTIPLE
    )
    assert spacing.line_spacing == multiplier
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
    assert body[1][0][0].tag == f"{W}spacing"
    assert body[1][0][0].attrib == {
        f"{W}line": str(round(240 * multiplier)),
        f"{W}lineRule": "auto",
    }
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    single, multiple = generate(1.0), generate(1.25)
    with ZipFile(BytesIO(single)) as before, ZipFile(BytesIO(multiple)) as after:
        assert before.namelist() == after.namelist()
        changed = [name for name in before.namelist() if before.read(name) != after.read(name)]
        assert changed == ["word/document.xml"]
        part = changed[0]
        assert after.read(part) == before.read(part).replace(b'w:line="240"', b'w:line="300"')
    for suffix, data in [("single", single), ("multiple", multiple)]:
        path = Path(__file__).with_name(f"physical-auto-line-spacing-{suffix}.docx")
        if args.generate:
            path.write_bytes(data)
        else:
            assert data == path.read_bytes(), f"{path.name} differs from independent regeneration"
    print("Fixtures OK: explicit 1.0× and 1.25×, ordinary hard break, reproducible ZIPs")
