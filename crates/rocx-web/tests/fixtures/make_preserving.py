"""Regenerate the independent python-docx fixture; not needed to run tests."""

import argparse
from base64 import b64decode
from io import BytesIO
from pathlib import Path

from docx import Document
from docx.enum.text import WD_UNDERLINE
from docx.oxml import OxmlElement


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("fixture", choices=("preserving", "objects", "guarded-format"))
fixture = parser.parse_args().fixture

doc = Document()
if fixture == "preserving":
    doc.add_paragraph("Patch me")
    doc.add_paragraph().add_run("Unrelated bold").bold = True
    doc.add_paragraph()
    doc.add_table(rows=1, cols=1).cell(0, 0).text = "Untouched cell"
    doc.sections[0].header.paragraphs[0].text = "Untouched header"
elif fixture == "objects":
    # Independent of the native author's drawing encoder.
    doc.add_paragraph("Object controls")
    image = b64decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+j5ZsAAAAASUVORK5CYII="
    )
    doc.add_picture(BytesIO(image))
else:
    run = doc.add_paragraph().add_run("a🌱bc")
    run.underline = WD_UNDERLINE.THICK
    paragraph = doc.add_paragraph("Mirror indents")
    paragraph._p.get_or_add_pPr().append(OxmlElement("w:mirrorIndents"))
    doc.sections[0].header.paragraphs[0].text = "Untouched header"
doc.save(Path(__file__).with_name(f"{fixture}.docx"))
