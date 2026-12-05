"""Independent python-docx creation/readback and package preservation checks."""

from hashlib import sha256
from io import BytesIO
import unittest
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.section import WD_ORIENT, WD_SECTION
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Inches

from tools import webapp_insert_tools as menu
from tools.webapp_core_edits import CoreEdits


MAIN = "word/document.xml"
MAIN_RELS = "word/_rels/document.xml.rels"
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"


def save(word):
    buffer = BytesIO()
    word.save(buffer)
    return buffer.getvalue()


def parts(data):
    with ZipFile(BytesIO(data)) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def fixture():
    word = Document()
    header = word.sections[0].header.paragraphs[0]
    header.add_run("Authored header").italic = True
    paragraph = word.add_paragraph("😀Plan")
    paragraph.add_run(" Bold").bold = True
    word.add_table(1, 1).cell(0, 0).text = "Keep table"
    word.add_paragraph("Jump")
    word.add_paragraph("Unrelated").runs[0].italic = True
    return word


def edit(data, slot, start, end, command, /, **fields):
    return menu.apply(data, slot, start, end, "insertTools", {"command": command, **fields})


class InsertToolsTests(unittest.TestCase):
    def assert_preserved(self, source, output, allowed_changes=(), allowed_new=()):
        old, new = parts(source), parts(output)
        self.assertFalse(old.keys() - new.keys())
        self.assertEqual(new.keys() - old.keys(), set(allowed_new))
        self.assertEqual({name for name in old if old[name] != new[name]}, {MAIN, *allowed_changes})
        document = Document(BytesIO(output))
        self.assertEqual(document.sections[0].header.paragraphs[0].text, "Authored header")
        self.assertTrue(document.sections[0].header.paragraphs[0].runs[0].italic)
        self.assertEqual(document.tables[0].cell(0, 0).text, "Keep table")
        self.assertTrue(document.paragraphs[-1].runs[0].italic)
        return document

    def test_link_wraps_only_selected_run_and_stores_external_relationship(self):
        source = save(fixture())
        url = "https://example.org/report?year=2026&mode=read"
        output = edit(source, 0, 0, 5, "link", target=url)
        document = self.assert_preserved(source, output, allowed_changes=[MAIN_RELS])
        first = document.paragraphs[0]
        self.assertEqual(first.text, "😀Plan Bold")
        self.assertEqual([(run.text, run.bold) for run in first.runs], [(" Bold", True)])
        (link,) = first.hyperlinks
        self.assertEqual((link.text, link.address), ("😀Plan", url))
        rel = document.part.rels[link._element.get(qn("r:id"))]
        self.assertTrue(rel.is_external)
        self.assertEqual(rel.target_ref, url)
        inserted = edit(source, 0, 5, 5, "link", target=url, label=" read more")
        self.assertEqual(Document(BytesIO(inserted)).paragraphs[0].text, "😀Plan read more Bold")

    def test_bookmark_and_internal_link_use_distinct_direct_body_slots(self):
        source = save(fixture())
        bookmarked = edit(source, 0, 0, 10, "bookmark", name="Plan")
        self.assert_preserved(source, bookmarked)
        self.assertEqual(menu.describe_document(bookmarked), {"insertTools": {"bookmarks": ["Plan"]}})
        linked = edit(bookmarked, 2, 0, 4, "bookmarkLink", target="Plan")
        document = self.assert_preserved(bookmarked, linked)
        p = document.paragraphs[0]
        self.assertEqual([child.tag for child in p._p], [
            W + "bookmarkStart", W + "r", W + "r", W + "bookmarkEnd",
        ])
        marker_start, marker_end = p._p[0], p._p[-1]
        self.assertEqual(marker_start.get(W + "name"), "Plan")
        self.assertEqual(marker_start.get(W + "id"), marker_end.get(W + "id"))
        (jump,) = document.paragraphs[1].hyperlinks
        self.assertEqual((jump.text, jump.fragment, jump.address), ("Jump", "Plan", ""))
        with self.assertRaises(ValueError):
            edit(bookmarked, 2, 0, 4, "bookmark", name="pLaN")
        with self.assertRaises(ValueError):
            edit(bookmarked, 2, 0, 4, "bookmarkLink", target="Missing")

    def test_new_bookmark_does_not_alias_existing_noncanonical_id(self):
        word = fixture()
        paragraph = word.paragraphs[-1]
        start, end = OxmlElement("w:bookmarkStart"), OxmlElement("w:bookmarkEnd")
        start.set(W + "name", "Existing")
        start.set(W + "id", " +0001 ")
        end.set(W + "id", "1")
        paragraph._p.insert(0, start)
        paragraph._p.append(end)
        source = save(word)
        output = edit(source, 2, 0, 4, "bookmark", name="Added")
        document = self.assert_preserved(source, output)
        self.assertEqual(document.paragraphs[-1]._p[0].get(W + "id"), " +0001 ")
        self.assertNotEqual(document.paragraphs[1]._p[0].get(W + "id"), "1")
        self.assertEqual(menu.describe_document(output)["insertTools"]["bookmarks"], ["Added", "Existing"])

    def test_unicode_symbol_and_hard_breaks_preserve_run_boundaries(self):
        source = save(fixture())
        output = edit(source, 0, 1, 1, "symbol", text="✓")
        document = self.assert_preserved(source, output)
        self.assertEqual(document.paragraphs[0].text, "😀✓Plan Bold")
        for command, kind in (("pageBreak", "page"), ("columnBreak", "column"), ("lineBreak", "textWrapping")):
            with self.subTest(command=command):
                document = self.assert_preserved(source, edit(source, 0, 5, 5, command))
                first, br, last = document.paragraphs[0].runs
                self.assertEqual((first.text, last.text, last.bold), ("😀Plan", " Bold", True))
                (leaf,) = br._r.findall(W + "br")
                self.assertEqual(leaf.get(W + "type", "textWrapping"), kind)

    def test_section_page_setup_uses_physical_owner_not_paragraph_index(self):
        word = fixture()
        word.add_section(WD_SECTION.NEW_PAGE)
        word.sections[1].page_width = Inches(7)
        word.sections[1].page_height = Inches(9)
        word.sections[1].header_distance = Inches(0.3)
        word.add_paragraph("Second section")
        word.add_paragraph("Preserved neighbor").runs[0].italic = True
        source = save(word)
        rows = menu.describe_rows(source, [0, 1, 2, 5, True, 100])
        self.assertEqual(set(rows), {0, 2, 5})
        self.assertEqual([rows[s]["insertTools"]["section"]["number"] for s in (0, 2, 5)], [1, 1, 2])
        output = edit(source, 5, 0, 0, "pageSetup", size="a4", orientation="landscape", margins="narrow")
        document = self.assert_preserved(source, output)
        first, second = document.sections
        self.assertEqual((first.page_width.inches, first.page_height.inches), (8.5, 11))
        self.assertEqual(second.orientation, WD_ORIENT.LANDSCAPE)
        self.assertEqual((second.page_width.twips, second.page_height.twips), (16838, 11906))
        self.assertEqual([second.left_margin.inches, second.right_margin.inches, second.top_margin.inches,
                          second.bottom_margin.inches], [0.5] * 4)
        self.assertEqual(second.header_distance.inches, 0.3)
        self.assertTrue(second.header.is_linked_to_previous)
        self.assertEqual(menu.describe_rows(output, [5])[5]["insertTools"]["section"]["orientation"], "landscape")

    def test_equal_columns_numbering_and_keep_rules_roundtrip(self):
        source = save(fixture())
        columns = edit(source, 2, 0, 0, "columns", count=3)
        numbering = edit(columns, 2, 0, 0, "pageNumbering", format="upperRoman", start=7)
        output = edit(numbering, 2, 0, 0, "keepRules",
                      keepWithNext=True, keepTogether=True, widowControl=False, pageBreakBefore=True)
        document = self.assert_preserved(source, output)
        section = document.sections[0]._sectPr
        self.assertEqual(section.find(W + "cols").get(W + "num"), "3")
        self.assertEqual(section.find(W + "cols").get(W + "space"), "720")
        self.assertEqual(section.find(W + "pgNumType").attrib, {W + "fmt": "upperRoman", W + "start": "7"})
        fmt = document.paragraphs[1].paragraph_format
        self.assertEqual((fmt.keep_with_next, fmt.keep_together, fmt.widow_control, fmt.page_break_before),
                         (True, True, False, True))
        cleared = edit(output, 2, 0, 0, "keepRules", keepWithNext=None)
        self.assertIsNone(Document(BytesIO(cleared)).paragraphs[1].paragraph_format.keep_with_next)
        continued = edit(cleared, 2, 0, 0, "pageNumbering", start=None)
        self.assertEqual(Document(BytesIO(continued)).sections[0]._sectPr.find(W + "pgNumType").attrib,
                         {W + "fmt": "upperRoman"})
        self.assertEqual(edit(continued, 2, 0, 0, "keepRules", widowControl=False), continued)
        self.assertEqual(edit(source, 2, 0, 0, "keepRules", keepTogether=None), source)

    def test_next_page_section_break_does_not_copy_or_discard_header_part(self):
        source = save(fixture())
        output = edit(source, 2, 4, 4, "sectionBreak")
        document = self.assert_preserved(source, output)
        self.assertEqual(len(document.sections), 2)
        self.assertEqual(document.sections[1].start_type, WD_SECTION.NEW_PAGE)
        self.assertTrue(document.sections[1].header.is_linked_to_previous)
        self.assertEqual([p.text for p in document.paragraphs], ["😀Plan Bold", "Jump", "", "Unrelated"])

    def test_create_unused_default_stories_and_never_replace_an_existing_one(self):
        word = Document()
        word.add_paragraph("Body")
        source = save(word)
        header = edit(source, 0, 0, 0, "header", text="New header")
        output = edit(header, 0, 0, 0, "footer", text="New footer")
        document = Document(BytesIO(output))
        section = document.sections[0]
        self.assertEqual(section.header.paragraphs[0].text, "New header")
        self.assertEqual(section.footer.paragraphs[0].text, "New footer")
        self.assertEqual(document.paragraphs[0].text, "Body")
        written = parts(output)
        self.assertEqual({k for k, v in parts(source).items() if written[k] != v},
                         {"[Content_Types].xml", MAIN, MAIN_RELS})
        with self.assertRaises(ValueError):
            edit(output, 0, 0, 0, "header", text="Overwrite")
        word = fixture()
        word.add_section()
        word.add_paragraph("Inherits header")
        with self.assertRaisesRegex(ValueError, "unused slot"):
            edit(save(word), 5, 0, 0, "header", text="Hide inherited header")

    def test_note_references_and_entries_are_independently_related(self):
        source = save(fixture())
        for command in ("footnote", "endnote"):
            with self.subTest(command=command):
                part = f"word/{command}s.xml"
                output = edit(source, 0, 5, 5, command, text="Preserving note ✨")
                document = self.assert_preserved(source, output, allowed_changes=[MAIN_RELS, "[Content_Types].xml"],
                                                 allowed_new=[part])
                first, mark, bold = document.paragraphs[0].runs
                self.assertEqual((first.text, bold.text, bold.bold), ("😀Plan", " Bold", True))
                reference = mark._r.find(W + command + "Reference")
                (entry,) = ET.fromstring(parts(output)[part]).findall(W + command)
                self.assertEqual(entry.get(W + "id"), reference.get(W + "id"))
                self.assertIsNotNone(entry.find(f".//{W + command}Ref"))
                self.assertEqual(entry.find(f".//{W}t").text, "Preserving note ✨")
                rels = list(ET.fromstring(parts(output)[MAIN_RELS]))
                self.assertTrue(any(r.get("Type").endswith("/" + command + "s")
                                    and r.get("Target") == f"{command}s.xml" for r in rels))
                second = edit(output, 2, 4, 4, command, text="Second note")
                self.assert_preserved(output, second, allowed_changes=[part])
                root = ET.fromstring(parts(second)[part])
                self.assertEqual([n.text for n in root.iter(W + "t")], ["Preserving note ✨", "Second note"])

    def test_refuses_unbound_ranges_unsafe_links_and_unmodeled_columns(self):
        word = fixture()
        source = save(word)
        attempts = [
            (1, 0, 0, "pageSetup", {"size": "letter"}),  # body table, not paragraph index
            (0, 0, 11, "keepRules", {"keepTogether": True}),
            (True, 0, 0, "columns", {"count": 2}),
            (0, 1, 1, "pageBreak", {}),
            (0, 5, 5, "pageBreak", {"extra": True}),
            (0, 0, 1, "symbol", {"text": "✓"}),
            (0, 0, 0, "symbol", {"text": "<raw>"}),
            (0, 1, 3, "link", {"target": "https://example.org/"}),
            (0, 5, 10, "link", {"target": "https://example.org/"}),  # bold
            (0, 0, 5, "link", {"target": "javascript:alert(1)"}),
            (0, 0, 5, "link", {"target": "https://trusted.test@elsewhere.test"}),
            (0, 0, 5, "link", {"target": "https://trusted.test\\@elsewhere.test"}),
            (0, 0, 5, "link", {"target": "https://trusted.test/\rhidden"}),
            (0, 1, 10, "bookmark", {"name": "Unbound"}),
            (0, 0, 5, "bookmark", {"name": "not a name"}),
            (0, 5, 5, "footnote", {"text": "Multiple\nlines"}),
            (0, 0, 0, "pageSetup", {"margins": "custom"}),
            (0, 0, 0, "columns", {"count": True}),
            (0, 0, 0, "keepRules", {"keepTogether": "true"}),
            (0, 0, 0, "pageNumbering", {"start": -1}),
            (0, 0, 0, "pageNumber", {}),  # no PAGE field insertion
            (0, 0, 0, "sectionBreak", {}),
        ]
        for slot, start, end, command, fields in attempts:
            with self.subTest(slot=slot, start=start, command=command, fields=fields):
                with self.assertRaises(ValueError):
                    edit(source, slot, start, end, command, **fields)
        columns = word.sections[0]._sectPr.find(W + "cols")
        columns.set(W + "equalWidth", "false")
        column = OxmlElement("w:col")
        column.set(W + "w", "2400")
        columns.append(column)
        with self.assertRaisesRegex(ValueError, "unequal column widths"):
            edit(save(word), 2, 0, 0, "columns", count=2)

    def test_page_setup_leaves_room_for_stored_columns(self):
        word = fixture()
        section = word.sections[0]
        section.page_width = Inches(11)
        section.page_height = Inches(8.5)
        section.orientation = WD_ORIENT.LANDSCAPE
        section.left_margin = section.right_margin = Inches(3)
        columns = section._sectPr.find(W + "cols")
        columns.set(W + "num", "2")
        columns.set(W + "space", "4320")  # Three-inch inter-column gap
        with self.assertRaisesRegex(ValueError, "space for the stored columns"):
            edit(save(word), 0, 0, 0, "pageSetup", orientation="portrait")

    def test_native_service_reopens_and_downloads_exact_page_edits(self):
        service = CoreEdits()
        source = save(fixture())
        opened = service.open(source)
        self.assertEqual(opened["catalog"]["insertTools"]["bookmarks"], [])
        self.assertTrue(opened["rows"][0]["insertTools"]["inline"])

        def submit(model, offset, command, **fields):
            return service.format({
                **{key: model[key] for key in ("opening", "revision", "sourceSha256")},
                "row": model["rows"][0]["id"], "start": offset, "end": offset,
                "kind": "insertTools", "value": {"command": command, **fields},
            })

        layout = submit(opened, 0, "pageSetup", orientation="landscape")
        edited = submit(layout, 5, "pageBreak")
        data = service.download(edited["opening"], edited["revision"])
        self.assertEqual(sha256(data).hexdigest(), edited["sourceSha256"])
        document = self.assert_preserved(source, data)
        self.assertEqual(document.sections[0].orientation, WD_ORIENT.LANDSCAPE)
        self.assertEqual(len(document.paragraphs[0]._p.xpath('w:r/w:br[@w:type="page"]')), 1)
        self.assertEqual(service.download(opened["opening"], opened["revision"]), source)


if __name__ == "__main__":
    unittest.main()
