"""Regenerate the independent python-docx fixture; not needed to run tests."""

from pathlib import Path

from docx import Document


doc = Document()
doc.add_paragraph("Patch me")
doc.add_paragraph().add_run("Unrelated bold").bold = True
doc.add_paragraph()
doc.add_table(rows=1, cols=1).cell(0, 0).text = "Untouched cell"
doc.sections[0].header.paragraphs[0].text = "Untouched header"
doc.save(Path(__file__).with_name("preserving.docx"))
