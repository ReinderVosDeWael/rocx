"""Exercise the local document library through the loopback HTTP API."""

from contextlib import contextmanager
from hashlib import sha256
from io import BytesIO
import json
import os
import re
import select
import socket
import subprocess
import sys
import unittest
from urllib.parse import urlencode
from unittest.mock import patch

from docx import Document

from tools import serve_editor_demo as demo
from tools.pg_test_library import temporary_library
from tools.tests.test_webapp_core_http import request, serving


class LibraryHTTPTests(unittest.TestCase):
    def setUp(self):
        self.dsn = self.enterContext(temporary_library())
        self.enterContext(patch.dict(os.environ, {
            "ROCX_AI_BASE_URL": "", "ROCX_AI_MODEL": "", "ROCX_AI_API_KEY": "",
        }))

    @contextmanager
    def editor_process(self, dsn, *, redact=()):
        env = dict(os.environ, ROCX_DATABASE_URL=dsn)
        with subprocess.Popen(
            [sys.executable, "-m", "tools.serve_editor_demo", "--port", "0"],
            env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        ) as proc:
            try:
                self.assertTrue(select.select([proc.stdout], [], [], 10)[0], "Editor startup timed out")
                line = proc.stdout.readline()
                address = re.fullmatch(r"Open http://127\.0\.0\.1:(\d+)/ \(Ctrl-C to stop\)\n", line)
                self.assertIsNotNone(address, "Editor did not announce a loopback address")
                yield int(address[1])
            finally:
                proc.terminate()
                try:
                    output, errors = proc.communicate(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    output, errors = proc.communicate()
                for marker in redact:
                    self.assertFalse(
                        marker in output or marker in errors,
                        "Editor process output exposed connection details",
                    )

    def checked(self, response, status, expected=None):
        actual, headers, payload = response
        self.assertEqual(status, actual, payload)
        self.assertEqual("no-store", headers["Cache-Control"])
        self.assertEqual("nosniff", headers["X-Content-Type-Options"])
        if expected is not None:
            self.assertEqual(expected, payload)
        return payload

    def post(self, port, path, payload, status=200):
        # Let the database-backed routes reach their own connection and SQL
        # deadlines before the test client gives up on a busy CI runner.
        timeout = 15 if path.startswith("library/") else 3
        response = request(port, "POST", f"/api/{path}", json.dumps(payload), {
            "Content-Type": "application/json; charset=UTF-8", "Origin": f"http://127.0.0.1:{port}",
        }, timeout=timeout)
        return self.checked(response, status)

    def native_open(self, port):
        doc = Document()
        doc.add_paragraph("🌱 old")
        doc.sections[0].header.paragraphs[0].text = "Keep header."
        original = demo.document_bytes(doc)
        response = request(port, "POST", "/api/core/open", original, {"Content-Type": demo.DOCX_TYPE})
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
        with self.editor_process(self.dsn) as port:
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

        with self.editor_process(self.dsn) as port:
            self.assertEqual({"documents": [head]}, self.post(port, "library/list", {}))
            self.download(port, accepted, status=404)
            self.post(port, "library/save", update, 409)  # Native opening handles do not survive restart.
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
            # Rebind the same durable save to the new native opening. Its old
            # base is stale for new writes but valid for an exact receipt replay.
            replay = self.save_request(model, update["requestId"], metadata)
            self.assertEqual(head, self.post(port, "library/save", replay))
            self.assertEqual({"documents": [head]}, self.post(port, "library/list", {}))
            doc = Document(BytesIO(canonical))
            self.assertEqual("🌱 new", doc.paragraphs[0].text)
            self.assertEqual("Keep header.", doc.sections[0].header.paragraphs[0].text)

            document = {"document": head["document"]}
            self.assertEqual({"revisions": [head, metadata]}, self.post(port, "library/history", document))
            restore = document | {"base": head["revision"], "revision": metadata["revision"], "requestId": "restore"}
            self.post(port, "library/restore", restore | {"base": metadata["revision"]}, 409)
            self.post(port, "library/restore", restore | {"data": "unexpected bytes"}, 400)
            restored = self.post(port, "library/restore", restore)
            self.assertEqual(metadata | {"revision": restored["revision"]}, restored)
            self.assertNotIn(restored["revision"], (metadata["revision"], head["revision"]))
            self.post(port, "library/save", self.save_request(model, "stale-after-restore", head), 409)

        with self.editor_process(self.dsn) as port:
            self.assertEqual(restored, self.post(port, "library/restore", restore))
            self.assertEqual({"revisions": [restored, head, metadata]}, self.post(port, "library/history", document))
            self.assertEqual({"documents": [restored]}, self.post(port, "library/list", {}))
            opened = self.post(port, "library/open", document)
            self.assertEqual(restored, opened["saved"])
            restored_bytes = self.download(port, opened["model"])
            self.assertEqual(original, restored_bytes)
            self.assertEqual(original, self.download(port, opened["model"], original=True))
            doc = Document(BytesIO(restored_bytes))
            self.assertEqual("🌱 old", doc.paragraphs[0].text)
            self.assertEqual("Keep header.", doc.sections[0].header.paragraphs[0].text)

    def test_two_tabs_conflict_without_losing_local_edits_or_durable_original(self):
        with serving(demo.make_server(0, library_dsn=self.dsn)) as port:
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

    def test_library_without_dsn_is_unavailable(self):
        with self.editor_process("") as port:
            self.assertEqual({"error": demo.LIBRARY_UNAVAILABLE}, self.post(port, "library/list", {}, 503))

    def test_unreachable_postgres_is_private_and_does_not_disable_either_editor(self):
        import psycopg
        from psycopg.conninfo import make_conninfo

        # Bind but do not listen: the port stays reserved and PostgreSQL
        # connections are refused by the kernel, without risking another DB.
        with socket.socket() as unavailable:
            unavailable.bind(("127.0.0.1", 0))
            db_port = unavailable.getsockname()[1]
            user, password, database = "secret-test-user", "secret-test-password", "secret-test-db"
            dsn = make_conninfo(
                hostaddr="127.0.0.1", port=db_port, dbname=database,
                user=user, password=password, connect_timeout=2,
            )
            with self.assertRaises(psycopg.OperationalError):
                psycopg.connect(dsn)
            with self.editor_process(dsn, redact=(user, password, database, str(db_port))) as port:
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
                self.assertEqual(error, self.post(port, "library/save", self.save_request(model, "no-db"), 503))
                accepted = self.accept(port, model, self.preview(port, model, "old", "editable"))
                self.assertEqual("🌱 editable", accepted["rows"][0]["text"])

    def test_storage_failure_returns_no_receipt_and_keeps_saved_head_and_native_edit(self):
        import psycopg

        with serving(demo.make_server(0, library_dsn=self.dsn)) as port:
            original, model = self.native_open(port)
            saved = self.post(port, "library/save", self.save_request(model, "before-error"))
            accepted = self.accept(port, model, self.preview(port, model, "old", "new"))
            update = self.save_request(accepted, "after-error", saved)
            with psycopg.connect(self.dsn, autocommit=True) as connection:
                connection.execute("""
                    CREATE FUNCTION fail_write() RETURNS trigger LANGUAGE plpgsql AS $$
                    BEGIN RAISE EXCEPTION 'private PostgreSQL error details'; END;
                    $$
                    """)
                connection.execute("""
                    CREATE TRIGGER fail_write BEFORE UPDATE OF head ON documents
                    FOR EACH ROW EXECUTE FUNCTION fail_write()
                    """)
                self.assertEqual({"error": demo.LIBRARY_UNAVAILABLE}, self.post(port, "library/save", update, 503))
                self.assertEqual({"documents": [saved]}, self.post(port, "library/list", {}))
                self.assertEqual(original, self.download(port, accepted, original=True))
                self.assertEqual(accepted["sourceSha256"], sha256(self.download(port, accepted)).hexdigest())
                connection.execute("ALTER TABLE documents DISABLE TRIGGER fail_write")
                head = self.post(port, "library/save", update)
                self.assertEqual(accepted["sourceSha256"], head["sha256"])
                connection.execute("ALTER TABLE documents ENABLE TRIGGER fail_write")
                document = {"document": saved["document"]}
                restore = document | {
                    "base": head["revision"], "revision": saved["revision"], "requestId": "restore-after-error",
                }
                self.assertEqual({"error": demo.LIBRARY_UNAVAILABLE}, self.post(port, "library/restore", restore, 503))
                self.assertEqual({"revisions": [head, saved]}, self.post(port, "library/history", document))
                connection.execute("DROP TRIGGER fail_write ON documents")
            restored = self.post(port, "library/restore", restore)
            self.assertEqual({"revisions": [restored, head, saved]}, self.post(port, "library/history", document))

    def test_invalid_requests_and_origin_get_private_errors(self):
        with serving(demo.make_server(0, library_dsn=self.dsn)) as port:
            path = "/api/library/list"
            for action in ("list", "history", "save", "restore", "open"):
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
                with serving(demo.make_server(0, library_dsn=self.dsn)) as nonnative:
                    self.post(nonnative, "library/open", {"document": "unknown"}, 503)
                    self.post(nonnative, "library/save", {}, 503)
                    self.assertEqual({"documents": []}, self.post(nonnative, "library/list", {}))

    def test_save_does_not_accept_client_package_bytes(self):
        with serving(demo.make_server(0, library_dsn=self.dsn)) as port:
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
