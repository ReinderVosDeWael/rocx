"""Independent python-docx fixtures and readback for native paragraph edits."""

from io import BytesIO
import unittest
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.style import WD_STYLE_TYPE
from docx.enum.text import WD_LINE_SPACING
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt, RGBColor

from tools import webapp_paragraph_format as options


_MAIN = "word/document.xml"
_STYLES = "word/styles.xml"


def _save(document):
    stream = BytesIO()
    document.save(stream)
    return stream.getvalue()


def _parts(data):
    with ZipFile(BytesIO(data)) as archive:
        return {entry.filename: archive.read(entry) for entry in archive.infolist()}


def _fixture():
    document = Document()
    normal = document.styles["Normal"]
    custom = document.styles.add_style("Meeting Notes", WD_STYLE_TYPE.PARAGRAPH)
    custom.base_style = normal
    custom.paragraph_format.space_before = Pt(6)
    document.styles.add_style("Reviewer Emphasis", WD_STYLE_TYPE.CHARACTER)
    document.sections[0].header.paragraphs[0].add_run("Original header").italic = True
    target = document.add_paragraph("😀Alpha ")
    target.add_run("bold").bold = True
    table = document.add_table(rows=1, cols=1)
    table.cell(0, 0).text = "Keep the table"
    neighbor = document.add_paragraph("Neighbor", style=custom)
    neighbor.paragraph_format.space_after = Pt(3)
    neighbor.paragraph_format.line_spacing = Pt(18)
    document.add_paragraph()
    return document


class ParagraphFormatTests(unittest.TestCase):
    def assert_preserved(self, original, edited, changed_part):
        before, after = _parts(original), _parts(edited)
        self.assertEqual(before.keys(), after.keys())
        self.assertEqual({name for name in before if before[name] != after[name]}, {changed_part})
        document = Document(BytesIO(edited))
        self.assertEqual(document.sections[0].header.paragraphs[0].text, "Original header")
        self.assertTrue(document.sections[0].header.paragraphs[0].runs[0].italic)
        self.assertEqual(document.tables[0].cell(0, 0).text, "Keep the table")
        first, neighbor, empty = document.paragraphs
        self.assertEqual(first.text, "😀Alpha bold")
        self.assertEqual([(run.text, run.bold) for run in first.runs], [("😀Alpha ", None), ("bold", True)])
        self.assertEqual(neighbor.text, "Neighbor")
        self.assertEqual(neighbor.style.style_id, "MeetingNotes")
        self.assertEqual(neighbor.paragraph_format.space_after.pt, 3)
        self.assertEqual(neighbor.paragraph_format.line_spacing.pt, 18)
        self.assertEqual(empty.text, "")
        return document

    def test_list_and_apply_existing_custom_paragraph_style(self):
        source = _save(_fixture())
        catalog = options.describe_document(source)
        self.assertIn({"id": "MeetingNotes", "name": "Meeting Notes"}, catalog["paragraphStyles"])
        self.assertNotIn("ReviewerEmphasis", [item["id"] for item in catalog["paragraphStyles"]])
        self.assertTrue(catalog["canCreateStyle"])
        rows = options.describe_paragraphs(source, [0, 1, 2, 3, 4])
        self.assertEqual(set(rows), {0, 2, 3})
        self.assertEqual(rows[2], {
            "paragraphStyleId": "MeetingNotes",
            "spacing": {"beforePt": None, "afterPt": 3, "lineMultiple": None},
        })
        self.assertIsNone(rows[0]["paragraphStyleId"])
        edited = options.apply(source, 0, 1, 1, "paragraphStyle", "MeetingNotes")
        document = self.assert_preserved(source, edited, _MAIN)
        self.assertEqual(document.paragraphs[0].style.style_id, "MeetingNotes")
        self.assertEqual(document.paragraphs[0].style.paragraph_format.space_before.pt, 6)
        self.assertEqual(options.describe_paragraphs(edited, [0])[0]["paragraphStyleId"], "MeetingNotes")

    def test_create_named_style_based_on_normal_without_applying_it(self):
        source = _save(_fixture())
        created = options.apply(source, 0, 0, 0, "createStyle", "  Project Brief  ")
        document = self.assert_preserved(source, created, _STYLES)
        definition = document.styles["Project Brief"]
        self.assertEqual(definition.type, WD_STYLE_TYPE.PARAGRAPH)
        self.assertTrue(definition.element.customStyle)
        self.assertEqual(definition.base_style.style_id, "Normal")
        self.assertEqual(document.paragraphs[0].style.style_id, "Normal")
        catalog = options.describe_document(created)["paragraphStyles"]
        self.assertIn({"id": definition.style_id, "name": "Project Brief"}, catalog)

        applied = options.apply(created, 0, 0, 0, "paragraphStyle", definition.style_id)
        document = self.assert_preserved(created, applied, _MAIN)
        self.assertEqual(document.paragraphs[0].style.style_id, definition.style_id)
        with self.assertRaises(ValueError):
            options.apply(created, 0, 0, 0, "createStyle", "ProjectBrief")

    def test_create_formatted_style_writes_word_definition_and_preserves_direct_run_overrides(self):
        document = _fixture()
        override = document.paragraphs[0].runs[1]
        override.font.size = Pt(11)
        override.font.color.rgb = RGBColor.from_string("FF0077")
        source = _save(document)

        created = options.apply(source, 0, 0, 0, "createStyle", {
            "name": "Brief Emphasis", "basedOn": "MeetingNotes",
            "fontSizePt": 19.5, "color": "#2a5FA0",
        })
        document = self.assert_preserved(source, created, _STYLES)
        self.assertEqual(document.paragraphs[0].style.style_id, "Normal")
        style = document.styles["Brief Emphasis"]
        self.assertEqual(style.base_style.style_id, "MeetingNotes")
        self.assertEqual(style.font.size.pt, 19.5)
        self.assertEqual(style.font.color.rgb, RGBColor.from_string("2A5FA0"))
        self.assertIsNone(style.paragraph_format.space_before)
        self.assertEqual(style.base_style.paragraph_format.space_before.pt, 6)

        root = ET.fromstring(_parts(created)[_STYLES])
        (definition,) = [
            node for node in root.findall(qn("w:style")) if node.get(qn("w:styleId")) == style.style_id
        ]
        self.assertEqual(definition.get(qn("w:type")), "paragraph")
        self.assertEqual(definition.get(qn("w:customStyle")), "1")
        self.assertEqual(definition.find(qn("w:basedOn")).get(qn("w:val")), "MeetingNotes")
        self.assertEqual(definition.find(f"{qn('w:rPr')}/{qn('w:sz')}").get(qn("w:val")), "39")
        self.assertEqual(definition.find(f"{qn('w:rPr')}/{qn('w:color')}").get(qn("w:val")), "2A5FA0")

        applied = options.apply(created, 0, 0, 0, "paragraphStyle", style.style_id)
        paragraph = self.assert_preserved(created, applied, _MAIN).paragraphs[0]
        self.assertEqual(paragraph.style.style_id, style.style_id)
        inherited, override = paragraph.runs
        self.assertIsNone(inherited.font.size)
        self.assertIsNone(inherited.font.color.rgb)
        self.assertTrue(override.bold)
        self.assertEqual(override.font.size.pt, 11)
        self.assertEqual(override.font.color.rgb, RGBColor.from_string("FF0077"))

    def test_invalid_structured_definitions_are_rejected(self):
        source = _save(_fixture())
        default = {"name": "Project Brief", "basedOn": "Normal"}
        for value in [
            {"name": "No Base"},
            {**default, "basedOn": "Meeting Notes"},  # ID, not display name
            {**default, "basedOn": "ReviewerEmphasis"},  # character style
            {**default, "basedOn": "Missing"},
            {**default, "fontSizePt": 12.2},
            {**default, "fontSizePt": True},
            {**default, "fontSizePt": float("inf")},
            {**default, "fontSizePt": 1638.5},
            {**default, "color": "red"},
            {**default, "color": None},
            {**default, "fontSizePt": 14, "color": "#ZZZZZZ"},
            {**default, "unknown": 14},
        ]:
            with self.subTest(value=value), self.assertRaises(ValueError):
                options.apply(source, 0, 0, 0, "createStyle", value)
        self.assertNotIn("ProjectBrief", [item["id"] for item in options.describe_document(source)["paragraphStyles"]])

    def test_spacing_presets_and_point_precision_preserve_content(self):
        source = _save(_fixture())
        for multiple, rule in [
            (1, WD_LINE_SPACING.SINGLE), (1.15, WD_LINE_SPACING.MULTIPLE),
            (1.5, WD_LINE_SPACING.ONE_POINT_FIVE), (2, WD_LINE_SPACING.DOUBLE),
        ]:
            with self.subTest(multiple=multiple):
                value = {"beforePt": 0.05, "afterPt": 11.25, "lineMultiple": multiple}
                edited = options.apply(source, 0, 0, 11, "spacing", value)
                document = self.assert_preserved(source, edited, _MAIN)
                spacing = document.paragraphs[0].paragraph_format
                self.assertEqual(spacing.space_before.pt, value["beforePt"])
                self.assertEqual(spacing.space_after.pt, value["afterPt"])
                self.assertEqual(spacing.line_spacing, multiple)
                self.assertEqual(spacing.line_spacing_rule, rule)
                self.assertEqual(options.describe_paragraphs(edited, [0])[0]["spacing"], value)

    def test_partial_spacing_and_style_edits_leave_other_fields_unchanged(self):
        document = _fixture()
        paragraph = document.paragraphs[0]
        paragraph.style = document.styles["Meeting Notes"]
        paragraph.paragraph_format.space_before = Pt(4)
        paragraph.paragraph_format.line_spacing = Pt(14)
        source = _save(document)
        edited = options.apply(source, 0, 0, 0, "spacing", {"afterPt": 0})
        paragraph = self.assert_preserved(source, edited, _MAIN).paragraphs[0]
        self.assertEqual(paragraph.style.style_id, "MeetingNotes")
        self.assertEqual(paragraph.paragraph_format.space_before.pt, 4)
        self.assertEqual(paragraph.paragraph_format.space_after.pt, 0)
        self.assertEqual(paragraph.paragraph_format.line_spacing.pt, 14)
        self.assertEqual(paragraph.paragraph_format.line_spacing_rule, WD_LINE_SPACING.EXACTLY)

        restyled = options.apply(edited, 0, 0, 0, "paragraphStyle", "Normal")
        paragraph = self.assert_preserved(edited, restyled, _MAIN).paragraphs[0]
        self.assertEqual(paragraph.style.style_id, "Normal")
        self.assertEqual(paragraph.paragraph_format.space_before.pt, 4)
        self.assertEqual(paragraph.paragraph_format.space_after.pt, 0)
        self.assertEqual(paragraph.paragraph_format.line_spacing.pt, 14)

    def test_reapplying_stored_options_returns_exact_source_bytes(self):
        document = _fixture()
        document.paragraphs[1].paragraph_format.line_spacing = 1.5
        source = _save(document)
        self.assertEqual(options.apply(source, 2, 0, 0, "paragraphStyle", "MeetingNotes"), source)
        self.assertEqual(
            options.apply(source, 2, 0, 0, "spacing", {"afterPt": 3, "lineMultiple": 1.5}), source,
        )

    def test_invalid_requests_cannot_produce_an_edit(self):
        source = _save(_fixture())
        for kind, value in [
            ("spacing", {"beforePt": 5, "lineMultiple": "1.5"}),
            ("spacing", {"afterPt": 0.03}), ("spacing", {"afterPt": True}),
            ("spacing", {"afterPt": float("nan")}), ("spacing", {"afterPt": 10**30}),
            ("spacing", {"beforePt": -1}), ("spacing", {"before": 5}), ("spacing", {}),
            ("paragraphStyle", "Meeting Notes"), ("paragraphStyle", "ReviewerEmphasis"),
            ("createStyle", "Bad\nName"), ("createStyle", "  "),
        ]:
            with self.subTest(kind=kind, value=value), self.assertRaises(ValueError):
                options.apply(source, 0, 0, 0, kind, value)
        for slot, start, end in [(1, 0, 0), (0, 2, 1), (0, 0, 12), (True, 0, 0)]:
            with self.subTest(slot=slot, start=start, end=end), self.assertRaises(ValueError):
                options.apply(source, slot, start, end, "spacing", {"beforePt": 5})
        self.assertIsNone(options.describe_paragraphs(source, [0])[0]["spacing"]["beforePt"])
        empty_edited = options.apply(source, 3, 0, 0, "spacing", {"beforePt": 1})
        self.assertEqual(Document(BytesIO(empty_edited)).paragraphs[2].paragraph_format.space_before.pt, 1)

    def test_native_batch_rejects_competing_units_and_protected_paragraph(self):
        document = _fixture()
        target = document.paragraphs[0]
        target.paragraph_format.space_after = Pt(9)
        target._p.pPr.spacing.set(qn("w:afterAutospacing"), "1")
        source = _save(document)
        with self.assertRaises(ValueError):
            options.apply(source, 0, 0, 0, "spacing", {"beforePt": 4, "afterPt": 12})
        paragraph = Document(BytesIO(source)).paragraphs[0]
        self.assertIsNone(paragraph.paragraph_format.space_before)
        self.assertEqual(paragraph._p.pPr.spacing.get(qn("w:afterAutospacing")), "1")

        target._p.append(OxmlElement("w:sdt"))
        protected = _save(document)
        with self.assertRaises(ValueError):
            options.apply(protected, 0, 0, 0, "paragraphStyle", "MeetingNotes")

    def test_only_legacy_string_requires_normal(self):
        document = _fixture()
        document.styles["Meeting Notes"].base_style = None
        document.styles["Normal"].delete()
        source = _save(document)
        self.assertTrue(options.describe_document(source)["canCreateStyle"])
        with self.assertRaisesRegex(ValueError, "existing Normal"):
            options.apply(source, 0, 0, 0, "createStyle", "Project Brief")
        edited = options.apply(source, 0, 0, 0, "createStyle", {"name": "Project Brief", "basedOn": "MeetingNotes"})
        style = Document(BytesIO(edited)).styles["Project Brief"]
        self.assertEqual(style.base_style.style_id, "MeetingNotes")
        self.assertIsNone(style.font.size)
        self.assertIsNone(style.font.color.rgb)
