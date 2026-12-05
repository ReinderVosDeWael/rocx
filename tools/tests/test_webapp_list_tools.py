"""Independent DOCX readback of the web paragraph and list controls."""

from io import BytesIO
import unittest
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.text import WD_ALIGN_PARAGRAPH, WD_TAB_ALIGNMENT, WD_TAB_LEADER
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Pt

from tools.webapp_list_tools import apply, describe_document, describe_rows


_NS = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}


def parts(data):
    with ZipFile(BytesIO(data)) as package:
        return {name: package.read(name) for name in package.namelist()}


def xml_child(parent, name, **attributes):
    node = OxmlElement(f"w:{name}")
    for key, value in attributes.items():
        node.set(qn(f"w:{key}"), str(value))
    parent.append(node)
    return node


def save(document):
    output = BytesIO()
    document.save(output)
    return output.getvalue()


def fixture():
    document = Document()
    paragraph = document.add_paragraph()
    paragraph.add_run("A😀").bold = True
    paragraph.add_run(" list candidate").italic = True
    paragraph.paragraph_format.left_indent = Pt(10)
    paragraph.paragraph_format.right_indent = Pt(7)
    paragraph.paragraph_format.space_after = Pt(8)
    paragraph.paragraph_format.tab_stops.add_tab_stop(Pt(72), WD_TAB_ALIGNMENT.RIGHT, WD_TAB_LEADER.DOTS)
    paragraph.paragraph_format.tab_stops.add_tab_stop(Pt(144), WD_TAB_ALIGNMENT.CENTER)
    ppr = paragraph._p.pPr
    borders = ppr.insert_element_before(OxmlElement("w:pBdr"), "w:tabs")
    xml_child(borders, "bottom", val="single", sz=8, color="123456")
    ppr.insert_element_before(OxmlElement("w:shd"), "w:tabs").set(qn("w:fill"), "FFFFAA")
    document.add_paragraph("Second item")
    document.add_paragraph("Third item")
    document.add_table(1, 1).cell(0, 0).text = "Untouched cell"
    document.sections[0].header.paragraphs[0].text = "Untouched header"
    return document


def edit(data, command, slot=0, **options):
    return apply(data, slot, 1, 2, "listTools", {"command": command, **options})


def row(data, slot=0):
    return describe_rows(data, [slot])[slot]["listTools"]


def numbering_refs(data):
    return [
        (p._p.pPr.numPr.numId.val, p._p.pPr.numPr.ilvl.val)
        if p._p.pPr is not None and p._p.pPr.numPr is not None else None
        for p in Document(BytesIO(data)).paragraphs
    ]


class ListToolsTests(unittest.TestCase):
    def assert_preserved(self, original, result, changed=()):
        source, output = parts(original), parts(result)
        self.assertEqual(source.keys(), output.keys())
        self.assertEqual(
            {name for name in source if source[name] != output[name]},
            {"word/document.xml", *changed},
        )
        before, after = Document(BytesIO(original)), Document(BytesIO(result))
        self.assertEqual([p.text for p in before.paragraphs], [p.text for p in after.paragraphs])
        self.assertEqual(after.tables[0].cell(0, 0).text, "Untouched cell")
        self.assertEqual(after.sections[0].header.paragraphs[0].text, "Untouched header")
        p = after.paragraphs[0]
        self.assertIs(p.runs[0].bold, True)
        self.assertIs(p.runs[1].italic, True)
        self.assertEqual(p.paragraph_format.space_after.pt, 8)
        self.assertEqual(p._p.pPr.find(qn("w:shd")).get(qn("w:fill")), "FFFFAA")
        self.assertEqual(p._p.pPr.find(qn("w:pBdr")).find(qn("w:bottom")).get(qn("w:color")), "123456")

    def test_alignment_and_indents_preserve_other_properties(self):
        original = save(fixture())
        data = edit(original, "alignment", alignment="both")
        data = edit(data, "indents", indents={"leftPt": 12.35, "firstLinePt": -6})
        paragraph = Document(BytesIO(data)).paragraphs[0]
        self.assertEqual(paragraph.alignment, WD_ALIGN_PARAGRAPH.JUSTIFY)
        self.assertEqual(paragraph.paragraph_format.left_indent.pt, 12.35)
        self.assertEqual(paragraph.paragraph_format.right_indent.pt, 7)
        self.assertEqual(paragraph.paragraph_format.first_line_indent.pt, -6)
        self.assertEqual(row(data)["indents"], {"leftPt": 12.35, "rightPt": 7, "firstLinePt": -6})
        self.assertEqual(row(data)["alignment"], "both")
        self.assert_preserved(original, data)

        data = edit(data, "alignment", alignment=None)
        data = edit(data, "indents", indents={"leftPt": None, "firstLinePt": 5})
        paragraph = Document(BytesIO(data)).paragraphs[0]
        self.assertIsNone(paragraph.alignment)
        self.assertIsNone(paragraph.paragraph_format.left_indent)
        self.assertEqual(paragraph.paragraph_format.first_line_indent.pt, 5)
        self.assertEqual(paragraph.paragraph_format.right_indent.pt, 7)
        self.assertNotIn(qn("w:hanging"), paragraph._p.pPr.ind.attrib)

    def test_set_replace_and_remove_one_tab_stop(self):
        original = save(fixture())
        data = edit(original, "setTab", positionPt=36, alignment="left", leader="none")
        data = edit(data, "setTab", positionPt=144, alignment="decimal", leader="hyphen")
        tabs = Document(BytesIO(data)).paragraphs[0].paragraph_format.tab_stops
        self.assertEqual(
            [(t.position.pt, t.alignment, t.leader) for t in tabs],
            [
                (36, WD_TAB_ALIGNMENT.LEFT, WD_TAB_LEADER.SPACES),
                (72, WD_TAB_ALIGNMENT.RIGHT, WD_TAB_LEADER.DOTS),
                (144, WD_TAB_ALIGNMENT.DECIMAL, WD_TAB_LEADER.DASHES),
            ],
        )
        self.assert_preserved(original, data)
        data = edit(data, "removeTab", positionPt=72)
        self.assertEqual(row(data)["tabs"], [
            {"positionPt": 36, "alignment": "left"},
            {"positionPt": 144, "alignment": "decimal", "leader": "hyphen"},
        ])
        data = edit(edit(data, "removeTab", positionPt=36), "removeTab", positionPt=144)
        self.assertEqual(row(data)["tabs"], [])
        self.assertIsNone(Document(BytesIO(data)).paragraphs[0]._p.pPr.tabs)

    def test_bullets_levels_and_removal_are_numbering_properties(self):
        original = save(fixture())
        self.assertTrue(describe_document(original)["listTools"]["canStartList"])
        self.assertEqual(describe_rows(original, [3, -1, True]), {})
        data = edit(original, "startList", style="bullet")
        reference, second, third = numbering_refs(data)
        self.assertEqual((reference[1], second, third), (0, None, None))
        self.assertEqual(row(data)["list"]["style"], "bullet")
        self.assertEqual(row(data)["list"]["levels"], list(range(1, 10)))
        self.assertFalse(row(data)["list"]["canRestart"])
        data = edit(data, "listLevel", level=9)
        self.assertEqual(numbering_refs(data)[0], (reference[0], 8))
        root = ET.fromstring(parts(data)["word/numbering.xml"])
        instance = root.find(f"w:num[@w:numId='{reference[0]}']", _NS)
        aid = instance.find("w:abstractNumId", _NS).get(qn("w:val"))
        target = root.find(f"w:abstractNum[@w:abstractNumId='{aid}']/w:lvl[@w:ilvl='8']", _NS)
        self.assertEqual(target.find("w:numFmt", _NS).get(qn("w:val")), "bullet")
        self.assertEqual(target.find("w:lvlText", _NS).get(qn("w:val")), "▪")
        self.assert_preserved(original, data, {"word/numbering.xml"})
        removed = edit(data, "removeList")
        self.assertEqual(numbering_refs(removed), [None, None, None])
        self.assertEqual(parts(removed)["word/numbering.xml"], parts(data)["word/numbering.xml"])

    def test_continue_and_restart_leave_shared_list_instance_untouched(self):
        original = save(fixture())
        data = edit(original, "startList", style="decimal")
        self.assertEqual(row(data, 1)["list"]["continueStyle"], "decimal")
        data = edit(data, "continueList", slot=1)
        data = edit(data, "continueList", slot=2)
        first, second, third = numbering_refs(data)
        self.assertEqual(first, second)
        self.assertEqual(first, third)
        self.assertIsNone(row(data, 1)["list"]["continueStyle"])
        self.assertTrue(row(data, 1)["list"]["canRestart"])
        restarted = edit(data, "restartList", slot=1)
        first_after, second_after, third_after = numbering_refs(restarted)
        self.assertEqual((first_after, third_after), (first, third))
        self.assertNotEqual(second_after[0], first[0])
        self.assertEqual(second_after[1], first[1])
        xml = ET.fromstring(parts(restarted)["word/numbering.xml"])
        old_num = xml.find(f"w:num[@w:numId='{first[0]}']", _NS)
        new_num = xml.find(f"w:num[@w:numId='{second_after[0]}']", _NS)
        self.assertIsNone(old_num.find("w:lvlOverride", _NS))
        self.assertEqual(old_num.find("w:abstractNumId", _NS).attrib, new_num.find("w:abstractNumId", _NS).attrib)
        self.assertEqual(new_num.find("w:lvlOverride[@w:ilvl='0']/w:startOverride", _NS).get(qn("w:val")), "1")
        self.assert_preserved(original, restarted, {"word/numbering.xml"})

    def test_create_list_when_document_has_no_numbering_part(self):
        document = Document()
        document.add_paragraph("Plain body")
        rel = next(rel for rel in document.part.rels.values() if rel.reltype == RT.NUMBERING)
        document.part.drop_rel(rel.rId)
        original = save(document)
        self.assertNotIn("word/numbering.xml", parts(original))
        data = edit(original, "startList", style="decimal")
        part = Document(BytesIO(data)).part.part_related_by(RT.NUMBERING)
        reference, level = numbering_refs(data)[0]
        self.assertEqual(level, 0)
        root = ET.fromstring(parts(data)[str(part.partname).lstrip("/")])
        self.assertIsNotNone(root.find(f"w:num[@w:numId='{reference}']", _NS))
        self.assertEqual(row(data)["list"]["style"], "decimal")

    def test_restart_preserves_other_levels_start_overrides(self):
        document = fixture()
        root = document.part.numbering_part.element
        abstract = xml_child(root, "abstractNum", abstractNumId=100)
        for level in range(2):
            definition = xml_child(abstract, "lvl", ilvl=level)
            xml_child(definition, "start", val=1)
            xml_child(definition, "numFmt", val="decimal")
            xml_child(definition, "lvlText", val=f"%{level + 1}.")
        instance = xml_child(root, "num", numId=200)
        xml_child(instance, "abstractNumId", val=100)
        for level, start in ((0, 3), (1, 9)):
            xml_child(xml_child(instance, "lvlOverride", ilvl=level), "startOverride", val=start)
        for paragraph in document.paragraphs[:2]:
            num_pr = paragraph._p.get_or_add_pPr().get_or_add_numPr()
            num_pr.get_or_add_ilvl().val = 1
            num_pr.get_or_add_numId().val = 200
        data = edit(save(document), "restartList")
        first, second, _ = numbering_refs(data)
        self.assertEqual(second, (200, 1))
        self.assertEqual(first[1], 1)
        root = ET.fromstring(parts(data)["word/numbering.xml"])
        for num_id, current_start in ((200, "9"), (first[0], "1")):
            starts = {
                item.get(qn("w:ilvl")): item.find("w:startOverride", _NS).get(qn("w:val"))
                for item in root.findall(f"w:num[@w:numId='{num_id}']/w:lvlOverride", _NS)
            }
            self.assertEqual(starts, {"0": "3", "1": current_start})

    def test_invalid_or_unmodeled_requests_are_not_rewritten(self):
        document = fixture()
        tab = document.paragraphs[0]._p.pPr.tabs[0]
        tab.set(qn("w:rsidR"), "ABCDEF12")
        original = save(document)
        with self.assertRaisesRegex(ValueError, "unsafe tab list"):
            edit(original, "setTab", positionPt=25, alignment="left", leader="none")
        for slot, command, options in (
            (0, "alignment", {"alignment": "sideways"}),
            (0, "indents", {"indents": {"leftPt": 0.01}}),
            (0, "setTab", {"positionPt": True, "alignment": "left", "leader": "none"}),
            (0, "restartList", {}),
            (0, "listLevel", {"level": 2}),
            (0, "continueList", {}),
            (0, "removeList", {}),
            (0, "startList", {"style": "decimal", "unused": True}),
            (0, "shading", {}),
            (3, "alignment", {"alignment": "right"}),
        ):
            with self.subTest(command=command, options=options), self.assertRaises(ValueError):
                edit(original, command, slot, **options)
        with self.assertRaisesRegex(ValueError, "scalar range"):
            apply(original, 0, 0, 999, "listTools", {"command": "alignment", "alignment": "left"})

    def test_unreadable_numbering_keeps_other_paragraph_properties_editable(self):
        document = fixture()
        num_pr = document.paragraphs[0]._p.pPr.get_or_add_numPr()
        num_pr.get_or_add_numId().val = 1
        original = save(document)
        self.assertFalse(row(original)["list"]["readable"])
        with self.assertRaisesRegex(ValueError, "stored numbering reference"):
            edit(original, "startList", style="bullet")
        data = edit(original, "alignment", alignment="right")
        paragraph = Document(BytesIO(data)).paragraphs[0]
        self.assertEqual(paragraph.alignment, WD_ALIGN_PARAGRAPH.RIGHT)
        self.assertEqual(paragraph._p.pPr.numPr.numId.val, 1)
        self.assertIsNone(paragraph._p.pPr.numPr.ilvl)


if __name__ == "__main__":
    unittest.main()
