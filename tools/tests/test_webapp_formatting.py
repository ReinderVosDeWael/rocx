"""Independently authored/read DOCX checks for native formatting."""

from io import BytesIO
import unittest
from unittest.mock import patch
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.style import WD_STYLE_TYPE
from docx.enum.text import WD_ALIGN_PARAGRAPH
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt, RGBColor

from tools import webapp_formatting as formatting


_W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
_MAIN = "word/document.xml"


def save(doc):
    stream = BytesIO()
    doc.save(stream)
    return stream.getvalue()


def parts(data):
    with ZipFile(BytesIO(data)) as package:
        return {name: package.read(name) for name in package.namelist()}


def body(xml):
    return list(ET.fromstring(xml).find(_W + "body"))


def span(start, end, *, bold=False, italic=False):
    return {"start": start, "end": end, "bold": bold, "italic": italic}


class WebappFormattingTests(unittest.TestCase):
    def test_middle_split_preserves_properties_and_unrelated_parts(self):
        document = Document()
        document.add_paragraph("Before").runs[0].bold = True
        document.add_table(rows=1, cols=1).cell(0, 0).text = "table content"
        paragraph = document.add_paragraph()
        paragraph.alignment = WD_ALIGN_PARAGRAPH.CENTER
        paragraph.paragraph_format.space_after = Pt(14)
        original = paragraph.add_run("🦊 a b ")
        original.italic = True
        original.font.strike = False
        original.font.color.rgb = RGBColor(0x12, 0xAB, 0x34)
        original.font.size = Pt(10.5)
        original.underline = True
        paragraph.add_run("unchanged")
        document.sections[0].header.paragraphs[0].text = "Header content"
        source = save(document)

        output = formatting.apply(source, 2, 2, 4, "bold", True)
        reopened = Document(BytesIO(output))
        self.assertEqual("🦊 a b unchanged", reopened.paragraphs[1].text)
        head, selected, tail, unchanged = reopened.paragraphs[1].runs
        self.assertEqual(["🦊 ", "a ", "b ", "unchanged"], [run.text for run in (head, selected, tail, unchanged)])
        self.assertEqual([None, True, None, None], [run.bold for run in (head, selected, tail, unchanged)])
        for run in (head, selected, tail):
            self.assertTrue(run.italic)
            self.assertIs(run.font.strike, False)
            self.assertEqual(RGBColor(0x12, 0xAB, 0x34), run.font.color.rgb)
            self.assertEqual(Pt(10.5), run.font.size)
            self.assertTrue(run.underline)
        self.assertEqual(
            [span(0, 2, italic=True), span(2, 4, bold=True, italic=True),
             span(4, 6, italic=True), span(6, 15)],
            formatting.describe(output, 2)["spans"],
        )
        old_parts, new_parts = parts(source), parts(output)
        old_body, new_body = body(old_parts.pop(_MAIN)), body(new_parts.pop(_MAIN))
        self.assertEqual(old_parts, new_parts)
        self.assertEqual([ET.tostring(n) for i, n in enumerate(old_body) if i != 2],
                         [ET.tostring(n) for i, n in enumerate(new_body) if i != 2])
        self.assertEqual(ET.tostring(old_body[2][0]), ET.tostring(new_body[2][0]))
        self.assertEqual(ET.tostring(old_body[2][-1]), ET.tostring(new_body[2][-1]))
        self.assertEqual(source, formatting.apply(source, 2, 1, 5, "italic", True))

    def test_cross_run_range_changes_only_selected_scalars(self):
        document = Document()
        paragraph = document.add_paragraph()
        paragraph.add_run("🧪ab").bold = True
        paragraph.add_run("cd")
        paragraph.add_run("efg").bold = True
        source = save(document)

        output = formatting.apply(source, 0, 1, 7, "italic", True)
        result = Document(BytesIO(output)).paragraphs[0]
        self.assertEqual(
            [("🧪", True, None), ("ab", True, True), ("cd", None, True), ("ef", True, True), ("g", True, None)],
            [(run.text, run.bold, run.italic) for run in result.runs],
        )
        output = formatting.apply(output, 0, 1, 3, "bold", False)
        self.assertEqual(
            [span(0, 1, bold=True), span(1, 5, italic=True), span(5, 7, bold=True, italic=True),
             span(7, 8, bold=True)],
            formatting.describe(output, 0)["spans"],
        )

    def test_split_keeps_font_and_explicit_baseline_override(self):
        document = Document()
        document.styles["Normal"].font.superscript = True
        run = document.add_paragraph("abc").runs[0]
        run.font.name = "Aptos"
        baseline = OxmlElement("w:vertAlign")
        baseline.set(qn("w:val"), "baseline")
        run._r.get_or_add_rPr().append(baseline)
        output = formatting.apply(save(document), 0, 0, 2, "italic", True)
        runs = Document(BytesIO(output)).paragraphs[0].runs
        self.assertEqual([("ab", True), ("c", None)], [(run.text, run.italic) for run in runs])
        for run in runs:
            self.assertEqual("Aptos", run.font.name)
            self.assertIs(run.font.superscript, False)
            self.assertIs(run.font.subscript, False)

    def test_style_chain_and_explicit_override_then_paragraph_style_change(self):
        document = Document()
        normal = document.styles["Normal"]
        normal.font.italic = True
        document.styles["Heading 1"].font.italic = False  # Style-level false doesn't clear.
        char = document.styles.add_style("Independent", WD_STYLE_TYPE.CHARACTER)
        char.font.italic = True
        paragraph = document.add_paragraph(style="Heading 1")
        paragraph.paragraph_format.keep_with_next = False
        paragraph.add_run("ab", style=char)
        paragraph.add_run("cd").italic = False
        paragraph.add_run("ef")
        source = save(document)
        self.assertEqual(
            {"style": "Heading1", "formatCandidate": True,
             "spans": [span(0, 4, bold=True), span(4, 6, bold=True, italic=True)]},
            formatting.describe(source, 0),
        )

        output = formatting.apply(source, 0, 1, 2, "bold", False)
        result = Document(BytesIO(output)).paragraphs[0]
        self.assertEqual(["a", "b", "cd", "ef"], [run.text for run in result.runs])
        self.assertIs(result.runs[1].bold, False)
        self.assertEqual("Independent", result.runs[1].style.style_id)
        output = formatting.apply(output, 0, 3, 3, "style", "Normal")
        result = Document(BytesIO(output)).paragraphs[0]
        self.assertEqual("Normal", result.style.style_id)
        self.assertIs(result.paragraph_format.keep_with_next, False)
        self.assertEqual([span(0, 4), span(4, 6, italic=True)], formatting.describe(output, 0)["spans"])
        self.assertEqual(output, formatting.apply(output, 0, 0, 0, "style", "Normal"))
        for style in ("Heading1", "Heading2", "Heading3"):
            output = formatting.apply(output, 0, 0, 0, "style", style)
            self.assertEqual(style, Document(BytesIO(output)).paragraphs[0].style.style_id)
            self.assertIs(Document(BytesIO(output)).paragraphs[0].paragraph_format.keep_with_next, False)

    def test_batch_projection_fails_closed_without_hiding_good_rows(self):
        document = Document()
        document.add_paragraph("Safe first")
        document.add_paragraph("Has\ttab")
        unknown = document.add_paragraph("Has unknown inherited formatting", style="Heading 2")
        unknown.style.element.get_or_add_rPr().append(OxmlElement("w:rPrChange"))
        unknown_run = document.add_paragraph("Has non-reconstructible direct formatting").runs[0]
        unknown_run.font.color.theme_color = 5
        document.add_table(rows=1, cols=1).cell(0, 0).text = "Not a body paragraph"
        document.add_paragraph("Safe last")
        source = save(document)
        with patch.object(formatting, "ZipFile", wraps=ZipFile) as open_zip:
            models = formatting.describe_rows(source, range(7))
            self.assertEqual(1, open_zip.call_count)
        for slot in (0, 5):
            self.assertEqual("Normal", models[slot]["style"])
            self.assertTrue(models[slot]["formatCandidate"])
        for slot in (1, 2, 3, 4, 6):
            with self.subTest(slot=slot):
                self.assertEqual({"style": None, "spans": [], "formatCandidate": False}, models[slot])
                with self.assertRaises(ValueError):
                    formatting.apply(source, slot, 0, 1, "bold", True)
        with self.assertRaises(ValueError):
            formatting.apply(source, 0, 0, 0, "style", "Heading2")

    def test_cross_paragraph_range_protects_unmarked_interior(self):
        document = Document()
        opening = document.add_paragraph("Open")
        marker = OxmlElement("w:bookmarkStart")
        marker.set(qn("w:id"), "9")
        marker.set(qn("w:name"), "Keep")
        opening._p.append(marker)
        document.add_paragraph("Inside")
        closing = document.add_paragraph("Close")
        marker = OxmlElement("w:bookmarkEnd")
        marker.set(qn("w:id"), "9")
        closing._p.insert(0, marker)
        document.add_paragraph("Outside")
        source = save(document)
        rows = formatting.describe_rows(source, range(4))
        self.assertEqual([False, False, False, True], [row["formatCandidate"] for row in rows.values()])
        with self.assertRaises(ValueError):
            formatting.apply(source, 1, 0, 3, "italic", True)
        output = formatting.apply(source, 3, 0, 3, "italic", True)
        self.assertEqual("Out", Document(BytesIO(output)).paragraphs[3].runs[0].text)

    def test_invalid_requests_and_malformed_packages(self):
        document = Document()
        document.add_paragraph("abc")
        data = save(document)
        for args in (
            (-1, 0, 1, "bold", True), (0, True, 2, "bold", True),
            (0, 1, 1, "bold", False), (0, 0, 4, "italic", True),
            (0, 0, 1, "bold", 1), (0, 0, 0, "style", "Title"),
            (0, 0, 1, "underline", True),
        ):
            with self.subTest(args=args), self.assertRaises(ValueError):
                formatting.apply(data, *args)
        self.assertFalse(formatting.describe(b"not a document", 0)["formatCandidate"])
        with self.assertRaises(ValueError):
            formatting.apply(b"not a document", 0, 0, 1, "bold", True)
