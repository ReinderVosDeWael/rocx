"""Preservation and eligibility checks against independently authored DOCX."""

from base64 import b64decode
from io import BytesIO
import unittest
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from lxml import etree

from tools.webapp_object_tools import apply, describe_rows


_MAIN = "word/document.xml"
_PNG = b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAF"
    "gAI/ScLbtAAAAABJRU5ErkJggg=="
)


def _fixture(*, protected=False, merged=False):
    doc = Document()
    before = doc.add_paragraph("Keep the bold neighbor")
    before.runs[0].bold = True

    table = doc.add_table(rows=2, cols=2)
    table.cell(0, 0).text = "Keep this text"
    table.cell(0, 0).paragraphs[0].runs[0].italic = True
    table.cell(1, 0).text = "Keep this row"
    if merged:
        table.cell(0, 0).merge(table.cell(0, 1))

    picture = doc.add_picture(BytesIO(_PNG))
    picture._inline.docPr.set("descr", "Original picture")

    link_paragraph = doc.add_paragraph("Before ")
    link = OxmlElement("w:hyperlink")
    link.set(qn("r:id"), doc.part.relate_to("https://example.invalid/original", RT.HYPERLINK, True))
    link.set(qn("w:tooltip"), "Original link")
    run = link_paragraph.add_run("linked words")
    run.italic = True
    link.append(run._r)
    link_paragraph._p.append(link)
    link_paragraph.add_run(" after")
    if protected:
        # An unclosed range at the targeted hyperlink must keep it guarded.
        start = OxmlElement("w:bookmarkStart")
        start.set(qn("w:id"), "5")
        start.set(qn("w:name"), "Protected")
        link.addprevious(start)
        end = OxmlElement("w:bookmarkEnd")
        end.set(qn("w:id"), "5")
        link.addnext(end)

    doc.sections[0].header.paragraphs[0].text = "Keep this header"
    stream = BytesIO()
    doc.save(stream)
    return stream.getvalue()


def _parts(data):
    with ZipFile(BytesIO(data)) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def _canonical(node):
    return etree.tostring(node, method="c14n", exclusive=True)


def _edit(data, slot, command, **fields):
    return apply(data, slot, 0, 0, "objectTools", {"command": command, **fields})


class ObjectToolsTests(unittest.TestCase):
    def setUp(self):
        self.source = _fixture()
        self.metadata = describe_rows(self.source, range(4))

    def assert_package_preserved(self, output):
        before, after = _parts(self.source), _parts(output)
        before_xml = etree.fromstring(before.pop(_MAIN))
        after_xml = etree.fromstring(after.pop(_MAIN))
        self.assertIn("word/header1.xml", before)
        self.assertIn("word/media/image1.png", before)
        self.assertEqual(before, after)
        return before_xml, after_xml

    def assert_only_attribute_changed(self, output, xpath, attribute, expected):
        before, after = self.assert_package_preserved(output)
        (old,) = before.xpath(xpath, namespaces=before.nsmap)
        (new,) = after.xpath(xpath, namespaces=after.nsmap)
        self.assertEqual(expected, new.get(attribute))
        new.set(attribute, old.get(attribute))
        self.assertEqual(_canonical(before), _canonical(after))

    def test_inline_metadata_and_exact_attribute_edits(self):
        self.assertEqual({1, 2, 3}, self.metadata.keys())
        (image,) = self.metadata[2]["objectTools"]
        (link,) = self.metadata[3]["objectTools"]
        self.assertEqual(("image", "Original picture"), (image["kind"], image["altText"]))
        self.assertEqual(("link", "Original link"), (link["kind"], link["tooltip"]))
        self.assertEqual(["setImageAltText"], image["commands"])
        self.assertEqual(["setLinkTooltip"], link["commands"])
        self.assertEqual(self.source, _edit(
            self.source, 2, "setImageAltText", target=image["target"], text=image["altText"],
        ))

        value = 'Revised <leaf> & "branch" 🌿'
        output = _edit(self.source, 2, "setImageAltText", target=image["target"], text=value)
        self.assert_only_attribute_changed(output, "//wp:inline/wp:docPr", "descr", value)
        output = _edit(self.source, 3, "setLinkTooltip", target=link["target"], text=value)
        self.assert_only_attribute_changed(output, "//w:hyperlink", qn("w:tooltip"), value)
        self.assertEqual(value, Document(BytesIO(output)).paragraphs[2].hyperlinks[0]._element.get(qn("w:tooltip")))
        cleared = _edit(self.source, 3, "setLinkTooltip", target=link["target"], text="")
        self.assert_only_attribute_changed(cleared, "//w:hyperlink", qn("w:tooltip"), None)

    def test_table_append_remove_and_layout_preserve_existing_content(self):
        (table,) = self.metadata[1]["objectTools"]
        self.assertEqual((2, 2, None), (table["rows"], table["columns"], table["layout"]))
        self.assertNotIn("removeEmptyTableRow", table["commands"])
        self.assertIn("removeEmptyTableColumn", table["commands"])
        bigger = _edit(self.source, 1, "appendTableRow")
        bigger = _edit(bigger, 1, "appendTableColumn")
        readback = Document(BytesIO(bigger)).tables[0]
        self.assertEqual((3, 3), (len(readback.rows), len(readback.columns)))
        self.assertEqual("", readback.cell(2, 2).text)
        self.assertTrue(readback.cell(0, 0).paragraphs[0].runs[0].italic)

        (expanded,) = describe_rows(bigger, [1])[1]["objectTools"]
        self.assertIn("removeEmptyTableRow", expanded["commands"])
        shrunk = _edit(bigger, 1, "removeEmptyTableRow")
        shrunk = _edit(shrunk, 1, "removeEmptyTableColumn")
        before, after = self.assert_package_preserved(shrunk)
        self.assertEqual(_canonical(before), _canonical(after))

        fixed = _edit(self.source, 1, "setTableLayout", layout="fixed")
        self.assertFalse(Document(BytesIO(fixed)).tables[0].autofit)
        self.assertEqual(fixed, _edit(fixed, 1, "setTableLayout", layout="fixed"))
        before, after = self.assert_package_preserved(fixed)
        (layout,) = after.xpath("//w:tblLayout", namespaces=after.nsmap)
        layout.getparent().remove(layout)
        self.assertEqual(_canonical(before), _canonical(after))

    def test_unsupported_objects_and_unbound_commands_fail_closed(self):
        self.assertNotIn(1, describe_rows(_fixture(merged=True), [1]))
        protected = _fixture(protected=True)
        self.assertNotIn(3, describe_rows(protected, [3]))
        link_target = self.metadata[3]["objectTools"][0]["target"]
        with self.assertRaises(ValueError):
            _edit(protected, 3, "setLinkTooltip", target=link_target + 1, text="try")
        with self.assertRaises(ValueError):
            _edit(self.source, 1, "removeEmptyTableRow")
        with self.assertRaises(ValueError):
            _edit(self.source, 0, "appendTableRow")
        with self.assertRaises(ValueError):
            _edit(self.source, 3, "setImageAltText", target=link_target, text="try")
        with self.assertRaises(ValueError):
            _edit(self.source, 3, "setLinkTooltip", target=link_target, text="invalid\nline")
        with self.assertRaises(ValueError):
            _edit(self.source, 3, "setLinkTooltip", target=True, text="try")
        with self.assertRaises(ValueError):
            _edit(self.source, 1, "appendTableColumn", index=0)
        with self.assertRaises(ValueError):
            apply(self.source, 1, 0, 1, "objectTools", {"command": "appendTableRow"})


if __name__ == "__main__":
    unittest.main()
