"""Exercise the local document library through the loopback HTTP API."""

import json
import os
import sqlite3
import unittest
from contextlib import closing
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlencode
from unittest.mock import patch

from docx import Document

from tools import serve_editor_demo as demo
from tools.tests.test_webapp_core_http import request, serving


class LibraryHTTPTests(unittest.TestCase):
    def setUp(self):
        temp = self.enterContext(TemporaryDirectory())
        self.db = Path(temp) / "library.sqlite3"
        self.enterContext(patch.dict(os.environ, {}, clear=True))

    def checked(self, response, status, expected=None):
        actual, headers, payload = response
        self.assertEqual(status, actual, payload)
        self.assertEqual("no-store", headers["Cache-Control"])
        self.assertEqual("nosniff", headers["X-Content-Type-Options"])
        if expected is not None:
            self.assertEqual(expected, payload)
        return payload

    def post(self, port, path, payload, status=200):
        response = request(port, "POST", f"/api/{path}", json.dumps(payload), {
            "Content-Type": "application/json; charset=UTF-8", "Origin": f"http://127.0.0.1:{port}",
        })
        return self.checked(response, status)

    def native_open(self, port):
        doc = Document()
        doc.add_paragraph("🌱 old")
        doc.sections[0].header.paragraphs[0].text = "Keep header."
        original = demo.document_bytes(doc)
        response = request(port, "POST", "/api/core/open", original, {"Content-Type": demo.DOCX_TYPE})
        if response[0] == 503:
            self.skipTest("Optional native rocx editor not installed.")
        return original, self.checked(response, 200)

    def download(self, port, model, *, original=False, status=200):
        query = urlencode({
            "opening": model["opening"], "revision": model["originalRevision" if original else "revision"],
        })
        return self.checked(request(port, "GET", f"/api/core/download?{query}"), status)

    def preview(self, port, model, old, new):
        selection = self.post(port, "core/selection", {
            "opening": model["opening"], "revision": model["revision"],
            "sourceSha256": model["sourceSha256"], "row": model["rows"][0]["id"],
            "start": 2, "end": 2 + len(old), "expectedOld": old,
        })
        return self.post(port, "core/preview", {**selection, "replacement": new})

    def accept(self, port, model, preview):
        return self.post(port, "core/accept", {
            "opening": model["opening"], "revision": model["revision"],
            "preview": preview["preview"], "outputSha256": preview["outputSha256"],
        })

    @staticmethod
    def save_request(model, request_id, saved=None):
        return {
            **{key: model[key] for key in ("opening", "revision", "sourceSha256")},
            "document": saved["document"] if saved else None,
            "base": saved["revision"] if saved else None,
            "name": "Seed report 🌱", "requestId": request_id,
        }

    def test_saves_only_committed_bytes_and_reopens_exact_original_after_restart(self):
        with serving(demo.make_server(0, library_path=self.db)) as port:
            self.assertEqual({"documents": []}, self.post(port, "library/list", {}))
            original, initial = self.native_open(port)
            self.assertEqual(original, self.download(port, initial, original=True))
            proposal = self.preview(port, initial, "old", "new")
            creation = self.save_request(initial, "initial-save")
            metadata = self.post(port, "library/save", creation)
            self.assertEqual({
                "document": metadata["document"], "revision": metadata["revision"],
                "name": creation["name"], "sha256": sha256(original).hexdigest(),
            }, metadata)
            self.assertEqual(metadata, self.post(port, "library/save", creation))
            self.assertEqual({"documents": [metadata]}, self.post(port, "library/list", {}))
            accepted = self.accept(port, initial, proposal)
            self.post(port, "library/save", self.save_request(initial, "stale-native", metadata), 409)
            update = self.save_request(accepted, "accepted-save", metadata)
            self.post(port, "library/save", {**update, "sourceSha256": metadata["sha256"]}, 409)
            head = self.post(port, "library/save", update)
            self.assertEqual(head, self.post(port, "library/save", update))
            self.assertEqual(metadata["document"], head["document"])
            self.assertNotEqual(metadata["revision"], head["revision"])
            canonical = self.download(port, accepted)
            self.assertEqual(proposal["outputSha256"], head["sha256"])
            self.assertEqual(sha256(canonical).hexdigest(), head["sha256"])

        with serving(demo.make_server(0, library_path=self.db)) as port:
            self.assertEqual({"documents": [head]}, self.post(port, "library/list", {}))
            self.download(port, accepted, status=404)
            opened = self.post(port, "library/open", {"document": head["document"]})
            self.assertEqual({"model", "saved"}, opened.keys())
            self.assertEqual(head, opened["saved"])
            model = opened["model"]
            self.assertNotEqual(accepted["opening"], model["opening"])
            self.assertNotEqual(accepted["revision"], model["revision"])
            self.assertNotEqual(accepted["originalRevision"], model["originalRevision"])
            self.assertNotEqual(accepted["rows"][0]["id"], model["rows"][0]["id"])
            self.assertEqual(head["sha256"], model["sourceSha256"])
            self.assertFalse(model["canUndo"])
            self.assertEqual(canonical, self.download(port, model))
            self.assertEqual(original, self.download(port, model, original=True))
            doc = Document(BytesIO(canonical))
            self.assertEqual("🌱 new", doc.paragraphs[0].text)
            self.assertEqual("Keep header.", doc.sections[0].header.paragraphs[0].text)

    def test_two_tabs_conflict_without_losing_local_edits_or_durable_original(self):
        with serving(demo.make_server(0, library_path=self.db)) as port:
            original, initial = self.native_open(port)
            saved = self.post(port, "library/save", self.save_request(initial, "create-tabs"))
            first = self.post(port, "library/open", {"document": saved["document"]})["model"]
            second = self.post(port, "library/open", {"document": saved["document"]})["model"]
            self.assertNotEqual(first["opening"], second["opening"])
            first_edit = self.accept(port, first, self.preview(port, first, "old", "first"))
            second_edit = self.accept(port, second, self.preview(port, second, "old", "second"))
            first_save = self.save_request(first_edit, "first-tab", saved)
            winner = self.post(port, "library/save", first_save)
            stale = self.save_request(second_edit, "second-tab", saved)
            self.post(port, "library/save", stale, 409)
            self.post(port, "library/save", {**first_save, "name": "Different request"}, 409)
            self.assertEqual(winner, self.post(port, "library/save", first_save))
            self.assertEqual({"documents": [winner]}, self.post(port, "library/list", {}))
            self.assertEqual("🌱 second", Document(BytesIO(self.download(port, second_edit))).paragraphs[0].text)
            reopened = self.post(port, "library/open", {"document": saved["document"]})
            self.assertEqual(winner, reopened["saved"])
            self.assertEqual("🌱 first", reopened["model"]["rows"][0]["text"])
            self.assertEqual(original, self.download(port, reopened["model"], original=True))

    def test_library_is_off_by_default_and_cannot_live_in_served_assets(self):
        with patch.dict(os.environ, {"ROCX_LIBRARY_PATH": str(self.db)}):
            with serving(demo.make_server(0)) as port:
                self.post(port, "library/list", {}, 404)
        self.assertFalse(self.db.exists())
        self.db.write_bytes(b"Existing local library")
        with patch.object(demo, "ASSETS", self.db.parent):
            with self.assertRaises(demo.RequestError):
                demo.make_server(0, library_path=self.db)
        self.assertEqual(b"Existing local library", self.db.read_bytes())

    def test_cli_library_path_precedence(self):
        home = self.db.parent
        for args, env, expected in (
            (["--library", "explicit.sqlite3"], {"ROCX_LIBRARY_PATH": "env.sqlite3"}, Path("explicit.sqlite3")),
            ([], {"ROCX_LIBRARY_PATH": "env.sqlite3"}, "env.sqlite3"),
            ([], {}, home / ".local/share/rocx/library.sqlite3"),
        ):
            with (
                self.subTest(args=args, env=env),
                patch.dict(os.environ, env),
                patch("sys.argv", ["serve_editor_demo.py", "--port", "0", *args]),
                patch.object(Path, "home", return_value=home),
                patch.object(demo, "make_server") as make_server,
                patch("builtins.print"),
            ):
                demo.main()
                make_server.assert_called_once_with(0, library_path=expected)

    def test_unusable_default_storage_does_not_disable_either_editor(self):
        self.db.touch()  # Not a directory: ensures init fails even when tests run as root.
        with patch.dict(os.environ, {"XDG_DATA_HOME": str(self.db)}):
            path = demo.default_library_path()
            self.assertEqual(self.db / "rocx/library.sqlite3", path)
            with serving(demo.make_server(0, library_path=path)) as port:
                error = {"error": demo.LIBRARY_UNAVAILABLE}
                self.assertEqual(error, self.post(port, "library/list", {}, 503))
                self.assertEqual(error, self.post(port, "library/open", {"document": "unknown"}, 503))
                status, _, exported = request(
                    port, "POST", "/api/export", json.dumps({"title": "Plain", "paragraphs": ["Still works."]}),
                    {"Content-Type": "application/json"},
                )
                self.assertEqual(200, status)
                self.assertEqual("Still works.", Document(BytesIO(exported)).paragraphs[-1].text)
                _, model = self.native_open(port)
                self.assertEqual(error, self.post(port, "library/save", self.save_request(model, "no-disk"), 503))
                accepted = self.accept(port, model, self.preview(port, model, "old", "editable"))
                self.assertEqual("🌱 editable", accepted["rows"][0]["text"])

    def test_storage_failure_returns_no_receipt_and_keeps_saved_head_and_native_edit(self):
        with serving(demo.make_server(0, library_path=self.db)) as port:
            original, model = self.native_open(port)
            saved = self.post(port, "library/save", self.save_request(model, "before-error"))
            accepted = self.accept(port, model, self.preview(port, model, "old", "new"))
            update = self.save_request(accepted, "after-error", saved)
            with closing(sqlite3.connect(self.db)) as connection:
                connection.execute(
                    "CREATE TRIGGER fail_write BEFORE UPDATE OF head ON documents "
                    "BEGIN SELECT RAISE(ABORT, 'private details'); END"
                )
                self.assertEqual({"error": demo.LIBRARY_UNAVAILABLE}, self.post(port, "library/save", update, 503))
                self.assertEqual({"documents": [saved]}, self.post(port, "library/list", {}))
                self.assertEqual(original, self.download(port, accepted, original=True))
                self.assertEqual(accepted["sourceSha256"], sha256(self.download(port, accepted)).hexdigest())
                connection.execute("DROP TRIGGER fail_write")
            self.assertEqual(accepted["sourceSha256"], self.post(port, "library/save", update)["sha256"])

    def test_invalid_requests_and_origin_get_private_errors(self):
        with serving(demo.make_server(0, library_path=self.db)) as port:
            path = "/api/library/list"
            for action in ("list", "save", "open"):
                for headers in (
                    {"Origin": "https://not-local.invalid"},
                    {"Host": "not-local.invalid"},
                    {"Sec-Fetch-Site": "cross-site"},
                ):
                    with self.subTest(action=action, headers=headers):
                        self.checked(request(port, "POST", f"/api/library/{action}", b"{}", {
                            "Content-Type": "application/json", **headers,
                        }), 403)
            for method in ("GET", "HEAD", "OPTIONS"):
                with self.subTest(method=method):
                    response = request(port, method, path)
                    self.checked(response, 405)
                    self.assertEqual("POST", response[1]["Allow"])
            for data in (b"[]", b'{"name":"\xff"}', b'{"a":0,"a":1}', b'{"a":NaN}'):
                with self.subTest(data=data):
                    self.checked(request(port, "POST", path, data, {"Content-Type": "application/json"}), 400)
            self.checked(request(port, "POST", path + "?", b"{}", {"Content-Type": "application/json"}), 400)
            self.checked(request(port, "POST", path, b"{}", {"Content-Type": "text/plain"}), 415)
            self.checked(request(port, "POST", path, b"{}", {
                "Content-Type": "application/json; charset=iso-8859-1",
            }), 415)
            self.checked(request(port, "POST", path, b"", {
                "Content-Type": "application/json", "Content-Length": str(demo.MAX_JSON + 1),
            }), 413)
            self.post(port, "library/list", {"extra": True}, 400)
            self.post(port, "library/missing", {}, 404)
            with patch.object(demo, "load_core_edits", return_value=(None, demo.RequestError)):
                with serving(demo.make_server(0, library_path=self.db)) as nonnative:
                    self.post(nonnative, "library/open", {"document": "unknown"}, 503)
                    self.post(nonnative, "library/save", {}, 503)
                    self.assertEqual({"documents": []}, self.post(nonnative, "library/list", {}))

    def test_save_does_not_accept_client_package_bytes(self):
        with serving(demo.make_server(0, library_path=self.db)) as port:
            _, model = self.native_open(port)
            save = self.save_request(model, "invalid-save")
            self.post(port, "library/save", {**save, "data": "untrusted upload"}, 400)
            self.post(port, "library/save", {**save, "sourceSha256": "invalid"}, 400)
            self.post(port, "library/save", {**save, "opening": "unknown"}, 409)
            self.post(port, "library/open", {"document": None}, 400)
            self.post(port, "library/open", {"document": "0" * 32}, 404)
            self.assertEqual({"documents": []}, self.post(port, "library/list", {}))


if __name__ == "__main__":
    unittest.main()
