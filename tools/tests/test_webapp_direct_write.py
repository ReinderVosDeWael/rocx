"""Qualify direct writing over loopback with independent DOCX readback."""

from hashlib import sha256
from io import BytesIO
import json
import os
import unittest
from unittest.mock import patch
from urllib.parse import urlencode
from zipfile import ZipFile

from docx import Document
from docx.enum.text import WD_BREAK
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from tools import serve_editor_demo as demo
from tools import webapp_core_edits as core
from tools.tests.test_webapp_core_http import request, serving


def fixture():
    doc = Document()
    doc.add_paragraph("Report", style="Title")
    doc.add_table(rows=1, cols=1).cell(0, 0).text = "🌱 old tail"
    target = doc.add_paragraph()
    target.add_run("🌱 ").bold = True
    target.add_run("old")
    target.add_run(" tail").italic = True
    doc.add_paragraph()
    doc.add_paragraph("Existing\nline break")
    doc.add_paragraph("Page").add_run().add_break(WD_BREAK.PAGE)
    start = OxmlElement("w:bookmarkStart")
    start.set(qn("w:id"), "1")
    start.set(qn("w:name"), "Review")
    doc.add_paragraph("Bookmark start")._p.append(start)
    doc.add_paragraph("Protected interior")
    doc.add_paragraph()
    end = OxmlElement("w:bookmarkEnd")
    end.set(qn("w:id"), "1")
    doc.add_paragraph("Bookmark end")._p.append(end)
    doc.add_paragraph().add_run()  # Bare w:r without an editable w:t.
    title = doc.add_paragraph(style="Title")
    title._p.addnext(OxmlElement("w:sdt"))
    doc.sections[0].header.paragraphs[0].text = "Keep header."
    return demo.document_bytes(doc)


def address(model):
    return {key: model[key] for key in ("opening", "revision")}


def target(model, text, row=2):
    return {
        **address(model), "sourceSha256": model["sourceSha256"],
        "row": model["rows"][row]["id"], "expectedOld": model["rows"][row]["text"],
        "text": text,
    }


def other_parts(data):
    with ZipFile(BytesIO(data)) as package:
        return {name: package.read(name) for name in package.namelist() if name != "word/document.xml"}


@unittest.skipIf(core.ImportedDocument is None, "native rocx editor unavailable")
class DirectWriteTests(unittest.TestCase):
    def setUp(self):
        with patch.dict(os.environ, {}, clear=True):
            server = demo.make_server(0)
        self.port = self.enterContext(serving(server))
        self.original = fixture()
        self.base = self.open_doc()

    def check(self, response, status):
        actual, headers, data = response
        self.assertEqual(status, actual, data)
        self.assertEqual("no-store", headers["Cache-Control"])
        return data

    def open_doc(self):
        return self.check(request(
            self.port, "POST", "/api/core/open", self.original, {"Content-Type": demo.DOCX_TYPE}
        ), 200)

    def post(self, action, payload, status=200):
        return self.check(request(
            self.port, "POST", f"/api/core/{action}", json.dumps(payload),
            {"Content-Type": "application/json", "Origin": f"http://127.0.0.1:{self.port}"},
        ), status)

    def download(self, model):
        return self.check(request(self.port, "GET", "/api/core/download?" + urlencode(address(model))), 200)

    def test_insert_replace_delete_unicode_and_preserve_formatting_and_undo(self):
        model = self.base
        for middle in ("🧪old", "e\u0301ld", "e\u0301"):
            with self.subTest(text=middle):
                model = self.post("write", target(model, f"🌱 {middle} tail"))
                output = self.download(model)
                self.assertEqual(model["sourceSha256"], sha256(output).hexdigest())
                self.assertEqual(other_parts(self.original), other_parts(output))
                readback = Document(BytesIO(output))
                paragraph = readback.paragraphs[1]
                self.assertEqual(f"🌱 {middle} tail", model["rows"][2]["text"])
                self.assertEqual([("🌱 ", True, None), (middle, None, None), (" tail", None, True)], [
                    (run.text, run.bold, run.italic) for run in paragraph.runs
                ])
                self.assertEqual("🌱 old tail", readback.tables[0].cell(0, 0).text)
                self.assertEqual("Keep header.", readback.sections[0].header.paragraphs[0].text)
        self.assertEqual(self.original, self.download(self.base))

    def test_writes_into_original_runless_paragraph_and_undo_restores_exact_bytes(self):
        base = self.base
        self.assertEqual([], Document(BytesIO(self.original)).paragraphs[2].runs)
        self.assertFalse(base["rows"][3]["candidate"])
        self.assertTrue(base["rows"][3]["writeCandidate"])
        self.assertEqual(base, self.post("write", target(base, "", 3)))

        written = self.post("write", target(base, "First line 🌱", 3))
        output = self.download(written)
        self.assertEqual("First line 🌱", Document(BytesIO(output)).paragraphs[2].text)
        self.assertEqual(other_parts(self.original), other_parts(output))
        self.assertEqual(self.original, self.download(base))
        restored = self.post("undo", address(written))
        self.assertFalse(restored["canUndo"])
        self.assertTrue(restored["rows"][3]["writeCandidate"])
        self.assertEqual(self.original, self.download(restored))

    def test_reinserts_into_deleted_paragraph_and_preserves_formatting_and_both_undo_steps(self):
        base = self.base
        emptied = self.post("write", target(base, ""))
        self.assertTrue(emptied["canUndo"])
        self.assertFalse(emptied["rows"][2]["candidate"])
        self.assertTrue(emptied["rows"][2]["writeCandidate"])
        blank = self.download(emptied)
        self.assertEqual(["", "", ""], [run.text for run in Document(BytesIO(blank)).paragraphs[1].runs])

        reinserted = self.post("write", target(emptied, "Again 🌾"))
        output = self.download(reinserted)
        self.assertEqual(other_parts(self.original), other_parts(blank))
        self.assertEqual(other_parts(self.original), other_parts(output))
        self.assertEqual([("", True, None), ("", None, None), ("Again 🌾", None, True)], [
            (run.text, run.bold, run.italic) for run in Document(BytesIO(output)).paragraphs[1].runs
        ])

        undone = self.post("undo", address(reinserted))
        self.assertTrue(undone["rows"][2]["writeCandidate"])
        self.assertEqual(blank, self.download(undone))
        restored = self.post("undo", address(undone))
        self.assertFalse(restored["canUndo"])
        self.assertEqual(base["sourceSha256"], restored["sourceSha256"])
        self.assertNotIn(restored["revision"], (base["revision"], emptied["revision"]))
        self.assertEqual(self.original, self.download(restored))
        self.assertTrue({r["id"] for r in restored["rows"]}.isdisjoint(r["id"] for r in base["rows"]))

    def test_conflicts_replay_noop_and_review_invalidation(self):
        base = self.base
        edit = target(base, "🌱 new tail")
        selected = self.post("selection", {
            **{key: edit[key] for key in ("opening", "revision", "sourceSha256", "row")},
            "start": 2, "end": 5, "expectedOld": "old",
        })
        for overrides in (
            {"sourceSha256": "0" * 64}, {"expectedOld": "wrong"}, {"row": self.open_doc()["rows"][2]["id"]},
        ):
            self.post("write", {**edit, **overrides}, 409)
        self.assertEqual(base, self.post("write", {**edit, "text": edit["expectedOld"]}))
        self.assertEqual(self.original, self.download(base))
        preview = self.post("preview", {**selected, "replacement": "review"})
        changed = self.post("write", edit)
        self.assertTrue(changed["canUndo"])
        self.assertNotEqual(base["revision"], changed["revision"])
        self.assertTrue({r["id"] for r in changed["rows"]}.isdisjoint(r["id"] for r in base["rows"]))
        self.post("accept", {**address(changed), **{
            key: preview[key] for key in ("preview", "outputSha256")
        }}, 409)
        self.post("write", edit, 409)
        self.post("write", {**edit, "text": "🌱 competing tail"}, 409)
        self.post("write", {**target(changed, "newer"), "row": edit["row"]}, 409)
        self.assertEqual(changed, self.post("write", target(changed, edit["text"])))
        restored = self.post("undo", address(changed))
        self.assertFalse(restored["canUndo"])
        self.assertEqual(self.original, self.download(restored))
        self.post("write", edit, 409)

    def test_rejects_unsupported_targets_and_splits_without_mutating(self):
        base = self.base
        for row, message in (
            (0, "read-only"),
            (1, "read-only"),
            (4, "embedded breaks"),
            (5, "embedded breaks"),
            (7, "unprotected body paragraph"),
            (8, "empty paragraph has unsupported markup or is in a protected range"),
            (10, "empty paragraph has unsupported markup or is in a protected range"),
            (11, "read-only"),
            (12, "read-only"),
        ):
            with self.subTest(row=row):
                self.assertFalse(base["rows"][row]["writeCandidate"])
                self.assertIn(message, self.post("write", target(base, "new", row), 422)["error"])
        # A guarded no-op is not a way to reach inside the protected bookmark.
        self.post("write", target(base, "Protected interior", 7), 422)
        self.post("write", target(base, "", 8), 422)
        for text, message in (
            ("🌱 old\n tail", "Splitting DOCX paragraphs"),
            ("🌱 old\u2029tail", "Splitting DOCX paragraphs"),
            ("🌱 old\ttail", "without tabs"),
            ("\ud800", "single-line XML text"),
        ):
            with self.subTest(text=text):
                self.assertIn(message, self.post("write", target(base, text), 422)["error"])
        self.post("write", {**target(base, "new"), "block": 2}, 400)
        self.assertEqual(base, self.post("undo", address(base)))
        self.assertEqual(self.original, self.download(base))
