"""Exercise preserving formatting and undo over loopback with native rocx."""

from hashlib import sha256
from io import BytesIO
import json
import os
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch
from urllib.parse import urlencode
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from lxml import etree

from tools import serve_editor_demo as demo
from tools import webapp_core_edits as core
from tools.tests.test_webapp_core_http import request, serving


def fixture():
    document = Document()
    document.add_paragraph("Report", style="Title")
    document.add_table(rows=1, cols=1).cell(0, 0).text = "🌱 old tail"
    row = document.add_paragraph("🌱 old")
    row.add_run(" tail").italic = True
    document.add_paragraph("Old\tprotected")
    document.sections[0].header.paragraphs[0].text = "Keep header."
    return demo.document_bytes(document)


def address(model):
    return {key: model[key] for key in ("opening", "revision")}


def target(model, row=2):
    return {
        **address(model), "sourceSha256": model["sourceSha256"],
        "row": model["rows"][row]["id"], "start": 2, "end": 5,
    }


def other_parts(data):
    with ZipFile(BytesIO(data)) as archive:
        return {name: archive.read(name) for name in archive.namelist() if name != "word/document.xml"}


@unittest.skipIf(core.ImportedDocument is None, "native rocx editor unavailable")
class FormatRouteTests(unittest.TestCase):
    def setUp(self):
        with patch.dict(os.environ, {}, clear=True):
            server = demo.make_server(0)
        self.port = self.enterContext(serving(server))
        self.original = fixture()
        self.initial = self.open_doc()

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

    def format(self, model, kind="bold", value=True, status=200, **overrides):
        return self.post("format", {**target(model), "kind": kind, "value": value, **overrides}, status)

    def download(self, model):
        return self.check(request(self.port, "GET", "/api/core/download?" + urlencode(address(model))), 200)

    def selection(self, model):
        return self.post("selection", {**target(model), "expectedOld": "old"})

    def test_format_and_undo_preserve_bytes_and_invalidate_reviews(self):
        base = self.initial
        row = base["rows"][2]
        self.assertTrue(row["formatCandidate"])
        self.assertEqual("Normal", row["style"])
        self.assertFalse(base["canUndo"])
        selected = self.selection(base)
        preview = self.post("preview", {**selected, "replacement": "proposed"})
        formatted = self.format(base)
        self.assertTrue(formatted["canUndo"])
        self.assertEqual("🌱 old tail", formatted["rows"][2]["text"])
        self.assertIn({"start": 2, "end": 5, "bold": True, "italic": False}, formatted["rows"][2]["spans"])
        self.assertNotEqual(base["revision"], formatted["revision"])
        self.assertNotEqual(row["id"], formatted["rows"][2]["id"])
        self.post("preview", {**selected, "replacement": "late"}, 409)
        self.post("accept", {**address(formatted), **{
            key: preview[key] for key in ("preview", "outputSha256")
        }}, 409)
        self.format(base, status=409)
        self.post("undo", address(base), 409)

        output = self.download(formatted)
        self.assertEqual(formatted["sourceSha256"], sha256(output).hexdigest())
        self.assertEqual(other_parts(self.original), other_parts(output))
        readback = Document(BytesIO(output))
        paragraph = readback.paragraphs[1]
        self.assertEqual("🌱 old tail", paragraph.text)
        self.assertEqual("old", "".join(run.text for run in paragraph.runs if run.bold))
        self.assertEqual(" tail", "".join(run.text for run in paragraph.runs if run.italic))
        self.assertEqual("🌱 old tail", readback.tables[0].cell(0, 0).text)

        current_selection = self.selection(formatted)
        restored = self.post("undo", address(formatted))
        self.assertFalse(restored["canUndo"])
        self.assertEqual(base["sourceSha256"], restored["sourceSha256"])
        self.assertNotIn(restored["revision"], (base["revision"], formatted["revision"]))
        self.assertNotIn(restored["rows"][2]["id"], (row["id"], formatted["rows"][2]["id"]))
        self.assertEqual(self.original, self.download(restored))
        self.assertEqual(self.original, self.download(base))
        self.post("preview", {**current_selection, "replacement": "late"}, 409)
        self.format(restored, row=row["id"], status=409)
        self.assertEqual(restored, self.post("undo", address(restored)))

    def test_undo_orders_real_commits_across_format_and_rewrite(self):
        base = self.initial
        selected = self.selection(base)
        same_text = self.post("preview", {**selected, "replacement": "old"})
        unchanged = self.post("accept", {**address(base), **{
            key: same_text[key] for key in ("preview", "outputSha256")
        }})
        self.assertEqual(base, unchanged)

        styled = self.format(base, "style", "Heading2", start=0, end=0)
        self.assertEqual("Heading2", styled["rows"][2]["style"])
        styled_bytes = self.download(styled)
        self.assertEqual("Heading2", Document(BytesIO(styled_bytes)).paragraphs[1].style.style_id)
        selection = self.selection(styled)
        self.assertEqual(styled, self.format(styled, "style", "Heading2", start=3, end=3))
        preview = self.post("preview", {**selection, "replacement": "new"})
        rewritten = self.post("accept", {**address(styled), **{
            key: preview[key] for key in ("preview", "outputSha256")
        }})
        self.assertEqual("🌱 new tail", rewritten["rows"][2]["text"])
        restored = self.post("undo", address(rewritten))
        self.assertTrue(restored["canUndo"])
        self.assertEqual(styled_bytes, self.download(restored))
        original = self.post("undo", address(restored))
        self.assertFalse(original["canUndo"])
        self.assertEqual(self.original, self.download(original))

    def test_undo_history_is_bounded_without_evicting_original_download(self):
        states = [self.initial]
        for index in range(core.MAX_UNDO + 1):
            # Alternate the direct value so each mutation produces a distinct commit.
            states.append(self.format(states[-1], "italic", index % 2 == 0))
            self.assertNotEqual(states[-1]["revision"], states[-2]["revision"])
        current = states[-1]
        for past in reversed(states[1:-1]):
            self.assertTrue(current["canUndo"])
            current = self.post("undo", address(current))
            self.assertEqual(past["sourceSha256"], current["sourceSha256"])
            self.assertNotEqual(past["revision"], current["revision"])
        self.assertFalse(current["canUndo"])
        self.assertEqual(self.original, self.download(self.initial))

    def test_cas_and_format_validation_do_not_mutate(self):
        base = self.initial
        twin = self.open_doc()
        for overrides in (
            {"revision": twin["revision"]},
            {"opening": twin["opening"]},
            {"row": twin["rows"][2]["id"]},
            {"sourceSha256": "0" * 64},
        ):
            with self.subTest(overrides=overrides):
                self.format(base, status=409, **overrides)
        for overrides in (
            {"start": True}, {"start": -1}, {"end": 1}, {"end": 2}, {"end": 999},
            {"kind": []}, {"kind": "underline"}, {"value": 1},
            {"kind": "style", "value": "Title"}, {"kind": "style", "value": {}},
        ):
            with self.subTest(overrides=overrides):
                self.post("format", {**target(base), "kind": "bold", "value": True, **overrides}, 422)
        for index in (0, 1, 3):
            with self.subTest(index=index):
                self.assertFalse(base["rows"][index].get("formatCandidate", False))
                self.format(base, row=base["rows"][index]["id"], status=422)
        self.format(base, sourceSha256="not a digest", status=400)
        self.post("undo", {**address(base), "extra": True}, 400)
        self.assertEqual(base, self.post("undo", address(base)))
        self.assertEqual(self.original, self.download(base))

    def test_routes_use_browser_request_controls(self):
        for action in ("format", "undo", "history", "restore"):
            with self.subTest(action=action):
                route = "/api/core/" + action
                wrong_method = request(self.port, "GET", route)
                self.check(wrong_method, 405)
                self.assertEqual("POST", wrong_method[1]["Allow"])
                json_headers = {"Content-Type": "application/json"}
                self.check(request(self.port, "POST", route, b"{}", {
                    **json_headers, "Sec-Fetch-Site": "cross-site",
                }), 403)
                self.check(request(self.port, "POST", route, b"{}", {"Content-Type": "text/plain"}), 415)
                self.check(request(self.port, "POST", route + "?", b"{}", json_headers), 400)
                self.check(request(self.port, "POST", route, b'{"row":1,"row":2}', json_headers), 400)
                self.check(request(self.port, "POST", route, b"", {
                    **json_headers, "Content-Length": str(demo.MAX_JSON + 1)
                }), 413)

    def test_optional_adapters_do_not_fall_back_to_other_edits(self):
        with (
            patch.object(core, "webapp_formatting", None),
            patch.object(core, "webapp_paragraph_format", None),
            patch.object(core, "webapp_tracked_edits", None),
            patch.object(core, "webapp_toolbar", None),
            patch.object(core, "webapp_history", None),
        ):
            base = self.open_doc()
            self.assertEqual({}, base["catalog"])
            self.assertTrue(base["rows"][2]["candidate"])
            self.format(base, status=503)
            self.format(base, "spacing", {}, status=503, start=0, end=0)
            self.post("history", address(base), 503)
            self.post("restore", {**address(base), "target": base["revision"]}, 503)
            selected = self.selection(base)
            for author in (None, "", "  ", "\t", "a" * (core.MAX_TRACKED_AUTHOR + 1)):
                with self.subTest(author=author):
                    self.post("preview", {**selected, "replacement": "new", "trackedAuthor": author}, 422)
            self.post("preview", {**selected, "replacement": "new", "trackedAuthor": "Reviewer"}, 503)
            review = self.post("preview", {**selected, "replacement": "new"})
            self.assertEqual(("old", "new"), (review["before"], review["after"]))
            self.assertEqual(self.original, self.download(base))

    def test_toolbar_uses_structural_slots_without_granting_rewrite_access(self):
        toolbar = SimpleNamespace(
            KINDS={"textTools", "objectTools"},
            describe_document=Mock(return_value={"toolbarCatalog": True}),
            describe_rows=Mock(return_value={1: {"tableTool": True, "candidate": True}}),
            apply=Mock(return_value=self.original),
        )
        with patch.object(core, "webapp_toolbar", toolbar):
            model = self.open_doc()
            table = model["rows"][1]
            self.assertTrue(model["catalog"]["toolbarCatalog"])
            self.assertTrue(table["tableTool"])
            self.assertFalse(table["candidate"])
            toolbar.describe_rows.assert_called_once_with(self.original, [0, 1, 2, 3])
            selection = {**target(model, 1), "start": 0, "end": 1, "expectedOld": "["}
            self.post("selection", selection, 422)
            payload = {**target(model, 1), "start": 0, "end": 0, "value": {"command": "example"}}
            self.post("format", {**payload, "kind": "textTools"}, 422)
            self.post("format", {**payload, "kind": "objectTools", "end": 1}, 422)
            toolbar.apply.assert_not_called()
            self.assertEqual(model, self.post("format", {**payload, "kind": "objectTools"}))
            toolbar.apply.assert_called_once_with(self.original, 1, 0, 0, "objectTools", payload["value"])

    @unittest.skipIf(core.webapp_toolbar is None, "toolbar registry unavailable")
    def test_native_table_tool_commits_through_its_read_only_placeholder(self):
        base = self.initial
        table = base["rows"][1]
        self.assertFalse(table["candidate"])
        [object_metadata] = table["objectTools"]
        self.assertIn("appendTableRow", object_metadata["commands"])
        changed = self.format(base, "objectTools", {"command": "appendTableRow"}, row=table["id"], start=0, end=0)
        self.assertFalse(changed["rows"][1]["candidate"])
        downloaded = Document(BytesIO(self.download(changed)))
        self.assertEqual(["🌱 old tail", ""], [row.cells[0].text for row in downloaded.tables[0].rows])
        self.assertEqual(self.original, self.download(base))

    @unittest.skipIf(core.webapp_history is None, "history adapter unavailable")
    def test_restore_is_head_bound_and_keeps_original_and_restored_snapshots(self):
        base = self.initial
        changed = self.format(base)
        changed_bytes = self.download(changed)
        self.post("history", address(base), 409)
        self.post("restore", {**address(base), "target": base["revision"]}, 409)
        self.post("restore", {**address(changed), "target": "unknown"}, 404)
        entries = self.post("history", address(changed))["entries"]
        self.assertEqual(
            [(changed["revision"], True, False), (base["revision"], False, True)],
            [(item["revision"], item["current"], item["original"]) for item in entries],
        )
        selected = self.selection(changed)
        restored = self.post("restore", {**address(changed), "target": base["revision"]})
        self.assertNotIn(restored["revision"], (base["revision"], changed["revision"]))
        self.assertNotIn(restored["rows"][2]["id"], (base["rows"][2]["id"], changed["rows"][2]["id"]))
        self.assertEqual(self.original, self.download(restored))
        self.assertEqual(self.original, self.download(base))
        self.post("preview", {**selected, "replacement": "late"}, 409)
        rebound = self.post("restore", {**address(restored), "target": restored["revision"]})
        self.assertNotEqual(restored["revision"], rebound["revision"])
        self.assertEqual(self.original, self.download(rebound))
        undone = self.post("undo", address(rebound))
        self.assertEqual(changed_bytes, self.download(undone))

    @unittest.skipIf(core.webapp_paragraph_format is None, "paragraph format adapter unavailable")
    def test_custom_style_catalog_and_spacing_follow_committed_snapshots(self):
        base = self.initial
        self.assertTrue(base["catalog"]["canCreateStyle"])
        self.assertEqual(
            {"beforePt": None, "afterPt": None, "lineMultiple": None},
            base["rows"][2]["spacing"],
        )
        created = self.format(base, "createStyle", "Field Notes", start=0, end=0)
        [custom] = [style for style in created["catalog"]["paragraphStyles"] if style["name"] == "Field Notes"]
        self.assertEqual(base["rows"][2]["paragraphStyleId"], created["rows"][2]["paragraphStyleId"])
        self.assertEqual(base["rows"][2].get("spans"), created["rows"][2].get("spans"))
        styled = self.format(created, "paragraphStyle", custom["id"], start=0, end=0)
        self.assertEqual(custom["id"], styled["rows"][2]["paragraphStyleId"])
        self.format(styled, "spacing", {"lineMultiple": 11}, 422, start=0, end=0)
        values = {"beforePt": 6, "afterPt": 12, "lineMultiple": 1.5}
        spaced = self.format(styled, "spacing", values, start=0, end=0)
        self.assertEqual(values, spaced["rows"][2]["spacing"])
        self.assertEqual(spaced, self.format(spaced, "spacing", values, start=0, end=0))
        paragraph = Document(BytesIO(self.download(spaced))).paragraphs[1]
        self.assertEqual("Field Notes", paragraph.style.name)
        self.assertEqual(6, paragraph.paragraph_format.space_before.pt)
        self.assertEqual(12, paragraph.paragraph_format.space_after.pt)
        self.assertEqual(1.5, paragraph.paragraph_format.line_spacing)
        restored = self.post("undo", address(spaced))
        self.assertEqual(styled["catalog"], restored["catalog"])
        self.assertEqual(styled["rows"][2]["spacing"], restored["rows"][2]["spacing"])

    @unittest.skipIf(core.webapp_tracked_edits is None, "tracked edit adapter unavailable")
    def test_tracked_accept_exports_the_exact_staged_packet(self):
        document = Document()
        document.add_paragraph("Report", style="Title")
        document.add_table(rows=1, cols=1).cell(0, 0).text = "old"
        document.add_paragraph("🌱 ").add_run("old")
        self.original = demo.document_bytes(document)
        base = self.open_doc()
        selection = self.selection(base)
        staged = []
        propose = core.webapp_tracked_edits.propose

        def capture(*args):
            data = propose(*args)
            staged.append(data)
            return data

        with patch.object(core.webapp_tracked_edits, "propose", side_effect=capture) as call:
            preview = self.post("preview", {**selection, "replacement": "new", "trackedAuthor": "Reviewer"})
            self.assertEqual(self.original, self.download(base))
            accepted = self.post("accept", {**address(base), **{
                key: preview[key] for key in ("preview", "outputSha256")
            }})
            call.assert_called_once_with(self.original, 2, 2, 5, "old", "new", "Reviewer")
        [packet] = staged
        self.assertEqual(packet, self.download(accepted))
        self.assertEqual(preview["outputSha256"], sha256(packet).hexdigest())
        with ZipFile(BytesIO(packet)) as archive:
            markup = etree.fromstring(archive.read("word/document.xml"))
        for kind, node, text in (("w:ins", "w:t", "new"), ("w:del", "w:delText", "old")):
            [revision] = markup.iter(qn(kind))
            self.assertEqual("Reviewer", revision.get(qn("w:author")))
            self.assertEqual([text], [fragment.text for fragment in revision.iter(qn(node))])
        self.assertTrue(accepted["canUndo"])
        restored = self.post("undo", address(accepted))
        self.assertEqual(self.original, self.download(restored))
