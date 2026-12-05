"""Export witnesses for native DOCX character editing."""

from io import BytesIO
import unittest
from zipfile import ZipFile

from docx import Document
from docx.enum.style import WD_STYLE_TYPE
from docx.oxml.ns import qn

from tools import webapp_text_tools as text_tools
from tools.webapp_core_edits import CoreEditError, CoreEdits


def fixture():
    doc = Document()
    doc.add_paragraph("Read-only neighbor").runs[0].bold = True
    doc.add_table(rows=1, cols=1).cell(0, 0).text = "Unrelated table"
    style = doc.styles.add_style("Accent witness", WD_STYLE_TYPE.CHARACTER)
    style.font.bold = True
    paragraph = doc.add_paragraph("🌱 Straße Ο")
    paragraph.runs[0].style = style
    paragraph.add_run("Σ tail").italic = True
    doc.add_paragraph("Tab\twitness")
    doc.sections[0].header.paragraphs[0].text = "Unrelated header"
    return document_bytes(doc)


def document_bytes(document):
    buffer = BytesIO()
    document.save(buffer)
    return buffer.getvalue()


def package_parts(data):
    with ZipFile(BytesIO(data)) as archive:
        return {name: archive.read(name) for name in archive.namelist() if name != "word/document.xml"}


class TextToolsTests(unittest.TestCase):
    def setUp(self):
        self.source = fixture()

    def edit(self, data, start, end, command, *argument):
        payload = {"command": command}
        if argument:
            payload["value"], = argument
        return text_tools.apply(data, 2, start, end, "textTools", payload)

    def readback(self, data):
        self.assertEqual(package_parts(self.source), package_parts(data))
        doc = Document(BytesIO(data))
        self.assertEqual("Unrelated table", doc.tables[0].cell(0, 0).text)
        self.assertTrue(doc.paragraphs[0].runs[0].bold)
        self.assertEqual("Tab\twitness", doc.paragraphs[2].text)
        return doc.paragraphs[1]

    def test_partial_range_properties_compose_and_preserve_character_style(self):
        data = self.source
        for command, value in (
            ("fontSize", 15.5), ("color", "#abcdef"), ("underline", True), ("strike", True),
        ):
            data = self.edit(data, 2, 8, command, value)
        paragraph = self.readback(data)
        self.assertEqual(["🌱 ", "Straße", " Ο", "Σ tail"], [run.text for run in paragraph.runs])
        before, selected, after, neighbor = paragraph.runs
        self.assertEqual(15.5, selected.font.size.pt)
        self.assertEqual("ABCDEF", str(selected.font.color.rgb))
        self.assertTrue(selected.underline)
        self.assertTrue(selected.font.strike)
        self.assertEqual("Accent witness", selected.style.name)
        self.assertEqual("Accent witness", before.style.name)
        self.assertEqual("Accent witness", after.style.name)
        self.assertIsNone(before.font.size)
        self.assertIsNone(after.font.strike)
        self.assertTrue(neighbor.italic)
        self.assertEqual({
            "start": 2, "end": 8, "fontSize": 15.5,
            "color": "#abcdef", "underline": "single", "strike": True,
        }, text_tools.describe_rows(data, [2])[2]["textTools"]["spans"][1])
        self.assertEqual(data, self.edit(data, 3, 5, "fontSize", 15.5))

    def test_font_and_script_survive_reopen_and_replacement(self):
        font = self.edit(self.source, 2, 8, "fontFamily", "Arial")
        paragraph = self.readback(font)
        self.assertEqual("Arial", paragraph.runs[1].font.name)
        self.assertIsNone(paragraph.runs[0].font.name)
        superscript = self.edit(font, 2, 8, "script", "superscript")
        self.assertTrue(self.readback(superscript).runs[1].font.superscript)
        subscript = self.edit(superscript, 2, 8, "script", "subscript")
        selected = self.readback(subscript).runs[1]
        self.assertTrue(selected.font.subscript)
        self.assertFalse(selected.font.superscript)
        partial = self.edit(subscript, 3, 7, "color", "#112233")
        fragments = self.readback(partial).runs[1:4]
        self.assertEqual(["S", "traß", "e"], [run.text for run in fragments])
        self.assertTrue(all(run.font.name == "Arial" and run.font.subscript for run in fragments))
        self.assertEqual([None, "112233", None], [
            str(run.font.color.rgb) if run.font.color.rgb is not None else None for run in fragments
        ])
        span = text_tools.describe_rows(subscript, [2])[2]["textTools"]["spans"][1]
        self.assertEqual("Arial", span["fontFamily"])
        self.assertEqual("subscript", span["script"])
        baseline = self.edit(subscript, 2, 8, "script", "baseline")
        self.assertEqual("baseline", text_tools.describe_rows(baseline, [2])[2]["textTools"]["spans"][1]["script"])
        cleared = self.edit(baseline, 2, 8, "clear")
        selected = self.readback(cleared).runs[1]
        self.assertIsNone(selected.font.name)
        self.assertIsNone(selected.font.subscript)
        self.assertEqual("Accent witness", selected.style.name)

    def test_mixed_runs_clear_only_selected_direct_properties(self):
        underlined = self.edit(self.source, 7, 12, "underline", True)
        struck = self.edit(underlined, 7, 12, "strike", True)
        data = self.edit(struck, 8, 11, "clear")
        paragraph = self.readback(data)
        self.assertEqual("🌱 Straße ΟΣ tail", paragraph.text)
        self.assertEqual("e ", "".join(run.text for run in paragraph.runs if run.underline))
        self.assertEqual("e ", "".join(run.text for run in paragraph.runs if run.font.strike))
        self.assertEqual(" tail", "".join(run.text for run in paragraph.runs if run.italic))
        self.assertIn(" Ο", [run.text for run in paragraph.runs])
        self.assertEqual(data, self.edit(data, 8, 11, "clear"))

    def test_change_case_uses_scalar_offsets_and_keeps_mixed_run_boundaries(self):
        upper = self.edit(self.source, 2, 11, "changeCase", "upper")
        paragraph = self.readback(upper)
        self.assertEqual(["🌱 STRASSE Ο", "Σ tail"], [run.text for run in paragraph.runs])
        self.assertTrue(paragraph.runs[1].italic)
        lower = self.edit(upper, 10, 12, "changeCase", "lower")
        paragraph = self.readback(lower)
        self.assertEqual(["🌱 STRASSE ο", "ς tail"], [run.text for run in paragraph.runs])
        self.assertEqual("Accent witness", paragraph.runs[0].style.name)
        self.assertTrue(paragraph.runs[1].italic)

    def test_toolbar_commits_downloadable_bytes_and_undo_restores_source(self):
        core = CoreEdits()
        base = core.open(self.source)
        address = {
            **{key: base[key] for key in ("opening", "revision", "sourceSha256")},
            "row": base["rows"][2]["id"], "start": 2, "end": 8,
        }
        payload = {
            **address, "kind": "textTools", "value": {"command": "fontFamily", "value": "Arial"},
        }
        revised = core.format(payload)
        self.assertEqual("Arial", revised["rows"][2]["textTools"]["spans"][1]["fontFamily"])
        output = core.download(revised["opening"], revised["revision"])
        self.assertEqual("Arial", self.readback(output).runs[1].font.name)
        with self.assertRaises(CoreEditError) as stale:
            core.format(payload)
        self.assertEqual(409, stale.exception.status)
        restored = core.undo({key: revised[key] for key in ("opening", "revision")})
        self.assertEqual(self.source, core.download(restored["opening"], restored["revision"]))

    def test_rejects_invalid_values_and_read_only_targets(self):
        for start, end, args in (
            (0, 0, ("underline", True)), (1, 500, ("clear",)),
            (0, 1, ("fontSize", True)), (0, 1, ("fontSize", 10.1)),
            (0, 1, ("fontFamily", "A\nB")), (0, 1, ("color", "#12345g")),
            (0, 1, ("script", "above")), (0, 1, ("underline", 1)),
            (0, 1, ("clear", True)), (0, 1, ("highlight", "yellow")),
        ):
            with self.subTest(start=start, end=end, command=args):
                with self.assertRaises(ValueError):
                    self.edit(self.source, start, end, *args)
        for slot in (1, 3):
            self.assertNotIn(slot, text_tools.describe_rows(self.source, [slot]))
            with self.assertRaises(ValueError):
                text_tools.apply(self.source, slot, 0, 1, "textTools", {"command": "clear"})

    def test_unmodeled_theme_font_is_not_reconstructed(self):
        doc = Document(BytesIO(self.source))
        run = doc.paragraphs[1].runs[0]
        run.font.name = "Arial"
        run._element.rPr.rFonts.set(qn("w:asciiTheme"), "majorHAnsi")
        data = document_bytes(doc)
        self.assertNotIn(2, text_tools.describe_rows(data, [2]))
        with self.assertRaises(ValueError):
            self.edit(data, 2, 8, "script", "superscript")


if __name__ == "__main__":
    unittest.main()
