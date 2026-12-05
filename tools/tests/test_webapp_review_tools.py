"""Independent Word-package checks for web review actions."""

import io
import unittest
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from tools.webapp_core_edits import CoreEdits
from tools.webapp_review_tools import apply, describe_document, describe_rows


def element(tag, **attrs):
    node = OxmlElement("w:" + tag)
    for key, value in attrs.items():
        node.set(qn("w:" + key), str(value))
    return node


def revision(paragraph, tag, ident, text, *, rich=False):
    wrapper = element(tag, id=ident, author="Ada", date="2025-01-02T03:04:05Z")
    run = element("r")
    leaf = element("delText" if tag == "del" else "t")
    leaf.text = text
    run.append(leaf)
    if rich:
        run.append(element("tab"))
    wrapper.append(run)
    paragraph._p.append(wrapper)
    return wrapper


def save(doc):
    result = io.BytesIO()
    doc.save(result)
    return result.getvalue()


def parts(data):
    with ZipFile(io.BytesIO(data)) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def command(data, name, slot=None, **fields):
    return apply(data, slot, 0, 0, "reviewTools", {"command": name, **fields})


def fixture():
    doc = Document()
    p = doc.add_paragraph("Before:")
    revision(p, "del", 100, "old")
    revision(p, "ins", 101, "new")
    p = doc.add_paragraph("Unrelated: ")
    anchor = p.add_run("bold")
    anchor.bold = True
    doc.add_comment(anchor, "First line\nSecond line", author="Reviewer", initials="R")
    table = doc.add_table(rows=1, cols=1)
    revision(table.cell(0, 0).paragraphs[0], "ins", 102, "table revision")
    header = doc.sections[0].header.paragraphs[0]
    header.text = "Header text"
    revision(header, "ins", 103, "header revision")
    return save(doc)


class ReviewToolsTest(unittest.TestCase):
    def test_service_reviews_otherwise_read_only_row_and_downloads_export(self):
        source = fixture()
        core = CoreEdits()
        opened = core.open(source)
        row = opened["rows"][0]
        self.assertFalse(row["candidate"])
        self.assertEqual(opened["catalog"]["reviewTools"]["reviewableCount"], 2)
        target = row["reviewTools"]["revisions"][1]["target"]
        model = core.format({
            **{key: opened[key] for key in ("opening", "revision", "sourceSha256")},
            "row": row["id"], "start": 0, "end": 0,
            "kind": "reviewTools", "value": {"command": "accept", "target": target},
        })
        self.assertEqual(model["catalog"]["reviewTools"]["reviewableCount"], 1)
        output = core.download(model["opening"], model["revision"])
        self.assertEqual(Document(io.BytesIO(output)).paragraphs[0].text, "Before:new")
        undone = core.undo({"opening": model["opening"], "revision": model["revision"]})
        self.assertEqual(core.download(undone["opening"], undone["revision"]), source)

    def test_inspects_existing_comment_text_range_and_direct_revision_metadata(self):
        data = fixture()
        review = describe_document(data)["reviewTools"]
        self.assertEqual(review["reviewableCount"], 2)
        self.assertEqual(review["commentCount"], 1)
        comment, = review["comments"]
        self.assertEqual((comment["author"], comment["text"]), ("Reviewer", "First line\nSecond line"))
        self.assertEqual(comment["bodyMarkers"], [
            {"block": 2, "kind": "commentRangeStart"}, {"block": 2, "kind": "commentRangeEnd"},
        ])
        rows = describe_rows(data, [0, 1, 2])
        deletion, insertion = rows[0]["reviewTools"]["revisions"]
        self.assertEqual((deletion["kind"], deletion["id"], deletion["text"]), ("deletion", "100", "old"))
        self.assertEqual((insertion["kind"], insertion["id"], insertion["text"]), ("insertion", "101", "new"))
        self.assertEqual(insertion["author"], "Ada")
        self.assertEqual(insertion["date"], "2025-01-02T03:04:05Z")
        self.assertEqual(rows[1]["reviewTools"]["revisions"], [])
        self.assertNotIn(2, rows)

    def test_accept_and_reject_one_leave_other_wrapper_untouched(self):
        data = fixture()
        for action, target, text, remaining in [
            ("accept", "0:1", "Before:new", "del"),
            ("reject", "0:0", "Before:old", "ins"),
        ]:
            with self.subTest(action=action):
                output = command(data, action, 0, target=target)
                doc = Document(io.BytesIO(output))
                p = doc.paragraphs[0]
                self.assertEqual(p.text, text)
                self.assertEqual([n.tag for n in p._p.xpath("./w:ins | ./w:del")], [qn(f"w:{remaining}")])
        with self.assertRaisesRegex(ValueError, "no longer on this paragraph"):
            command(data, "accept", 1, target="0:0")
        with self.assertRaisesRegex(ValueError, "direct-body paragraph"):
            command(data, "accept", 2, target="0:0")

    def test_bulk_only_changes_direct_body_and_keeps_package_payloads(self):
        data = fixture()
        before = parts(data)
        for action, text in [("acceptAll", "Before:new"), ("rejectAll", "Before:old")]:
            with self.subTest(action=action):
                output = command(data, action)
                after = parts(output)
                self.assertEqual(set(before), set(after))
                self.assertEqual({name for name in before if before[name] != after[name]},
                                 {"word/document.xml"})
                doc = Document(io.BytesIO(output))
                self.assertEqual(doc.paragraphs[0].text, text)
                self.assertFalse(doc.paragraphs[0]._p.xpath("./w:ins | ./w:del"))
                comment_paragraph = doc.paragraphs[1]
                self.assertTrue(comment_paragraph.runs[1].bold)
                self.assertEqual(len(comment_paragraph._p.xpath("./w:r/w:commentReference")), 1)
                self.assertEqual(len(doc.tables[0].cell(0, 0).paragraphs[0]._p.xpath("./w:ins")), 1)
                self.assertEqual(describe_document(output)["reviewTools"]["reviewableCount"], 0)
                self.assertEqual(command(output, action), output)

    def test_bulk_reviews_bold_and_paragraph_mark_as_one_change_each(self):
        doc = Document()
        marked = doc.add_paragraph()
        revision(marked, "ins", 100, "added paragraph")
        props = marked._p.get_or_add_pPr()
        rprops = element("rPr")
        rprops.append(element("ins", id=101, author="Ada", date="2025-01-02T03:04:05Z"))
        props.append(rprops)
        plain = doc.add_paragraph("Safe neighbor")
        bold = doc.add_paragraph("Weight").runs[0]
        bold.bold = True
        change = element("rPrChange", id=102, author="Ada")
        change.append(element("rPr"))
        bold._r.get_or_add_rPr().append(change)
        data = save(doc)

        self.assertEqual(describe_document(data)["reviewTools"]["reviewableCount"], 2)
        for action, texts, weight in [
            ("acceptAll", ["added paragraph", plain.text, "Weight"], True),
            ("rejectAll", [plain.text, "Weight"], None),
        ]:
            with self.subTest(action=action):
                output = Document(io.BytesIO(command(data, action)))
                self.assertEqual([p.text for p in output.paragraphs], texts)
                self.assertEqual(output.paragraphs[-1].runs[0].bold, weight)
                self.assertFalse(output._element.xpath(".//w:rPrChange | .//w:ins"))

    def test_native_failure_aborts_batch_and_unavailable_commands_are_rejected(self):
        doc = Document()
        revision(doc.add_paragraph(), "ins", 100, "rich", rich=True)
        revision(doc.add_paragraph(), "ins", 101, "simple")
        data = save(doc)
        with self.assertRaisesRegex(ValueError, "no longer on this paragraph"):
            command(data, "accept", 1, target="0:0")
        separately = command(data, "accept", 1, target="1:0")
        self.assertEqual(Document(io.BytesIO(separately)).paragraphs[1].text, "simple")
        with self.assertRaises(ValueError):
            command(data, "acceptAll")
        self.assertEqual(describe_document(data)["reviewTools"]["reviewableCount"], 2)
        for unsupported in ["addComment", "reply", "resolve", "grammar"]:
            with self.subTest(unsupported=unsupported), self.assertRaisesRegex(ValueError, "Unsupported"):
                command(data, unsupported, 0)

    def test_bulk_preserves_moves_and_individual_review_refuses_move_legs(self):
        doc = Document()
        move = doc.add_paragraph()
        for kind, start, wrapper in [("moveFrom", 104, 105), ("moveTo", 106, 107)]:
            move._p.append(element(kind + "RangeStart", id=start, name="Move1",
                                   author="Ada", date="2025-01-02T03:04:05Z"))
            revision(move, kind, wrapper, "moved")
            move._p.append(element(kind + "RangeEnd", id=start))
        revision(doc.add_paragraph("Direct: "), "ins", 108, "added")
        data = save(doc)
        self.assertEqual(describe_document(data)["reviewTools"]["unsupportedCount"], 2)
        source, destination = describe_rows(data, [0])[0]["reviewTools"]["revisions"]
        self.assertFalse(source["reviewable"])
        self.assertFalse(destination["reviewable"])
        with self.assertRaisesRegex(ValueError, "inspection-only"):
            command(data, "reject", 0, target=source["target"])
        reviewed = command(data, "acceptAll")
        output = Document(io.BytesIO(reviewed))
        self.assertEqual(output.paragraphs[1].text, "Direct: added")
        before, after = (ET.fromstring(parts(docx)["word/document.xml"]) for docx in (data, reviewed))
        path = f"./{qn('w:body')}/{qn('w:p')}"
        self.assertEqual(ET.tostring(after.find(path)), ET.tostring(before.find(path)))


if __name__ == "__main__":
    unittest.main()
