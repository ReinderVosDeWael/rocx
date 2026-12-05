"""Test native-edit HTTP glue independently of the installed native package."""

import json
import os
import unittest
from contextlib import contextmanager
from hashlib import sha256
from http.client import HTTPConnection
from io import BytesIO
from threading import Thread
from types import SimpleNamespace
from urllib.parse import urlencode
from unittest.mock import patch

from docx import Document

from tools import serve_editor_demo as demo


class FakeCoreEditError(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status


class FakeCoreEdits:
    def __init__(self):
        self.calls = []
        self.revisions = {}
        self.head = None
        self.preview_bytes = b"exact accepted package bytes"

    def open(self, data):
        self.calls.append(("open", data))
        self.revisions["original"] = data
        self.head = "original"
        return {"opening": "open-a", "revision": self.head}

    def selection(self, payload):
        self.calls.append(("selection", payload))
        return {"selection": "selection-a"}

    def preview(self, payload):
        self.calls.append(("preview", payload))
        return {"preview": "preview-a"}

    def accept(self, payload):
        self.calls.append(("accept", payload))
        if payload["revision"] != self.head:
            raise FakeCoreEditError(409, "Stale revision.")
        self.head = "accepted"
        self.revisions[self.head] = self.preview_bytes
        return {"revision": self.head}

    def download(self, opening, revision):
        self.calls.append(("download", opening, revision))
        if opening != "open-a" or revision not in self.revisions:
            raise FakeCoreEditError(404, "Unknown opening or revision.")
        return self.revisions[revision]


@contextmanager
def serving(server):
    with server:
        thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.01})
        thread.start()
        try:
            yield server.server_port
        finally:
            server.shutdown()
            thread.join()


@contextmanager
def running_editor(*, core_import_error=None):
    instances = []

    def make_fake():
        fake = FakeCoreEdits()
        instances.append(fake)
        return fake

    native = SimpleNamespace(CoreEdits=make_fake, CoreEditError=FakeCoreEditError)
    imports = [core_import_error] if core_import_error else [object(), native]
    with patch.dict(os.environ, {}, clear=True), patch.object(demo, "import_module", side_effect=imports):
        server = demo.make_server(0)
    with serving(server) as port:
        yield port, instances


def request(port, method, path, body=None, headers=None, *, timeout=3):
    connection = HTTPConnection("127.0.0.1", port, timeout=timeout)
    try:
        connection.request(method, path, body=body, headers=headers or {})
        response = connection.getresponse()
        data = response.read()
        if data and response.headers.get_content_type() == "application/json":
            data = json.loads(data)
        return response.status, response.headers, data
    finally:
        connection.close()


class WebappCoreHTTPTests(unittest.TestCase):
    def assert_private(self, response, status, payload=None):
        actual_status, headers, data = response
        self.assertEqual(status, actual_status, data)
        self.assertEqual("no-store", headers["Cache-Control"])
        if payload is not None:
            self.assertEqual(payload, data)
        return headers

    def post_json(self, port, action, payload):
        return request(
            port, "POST", f"/api/core/{action}", json.dumps(payload),
            {"Content-Type": "application/json", "Origin": f"http://127.0.0.1:{port}"},
        )

    def test_routes_snapshots_and_stale_accept(self):
        original = demo.export_docx({"title": "Imported", "paragraphs": ["Source text."]})
        original_path = "/api/core/download?opening=open-a&revision=original"
        accepted_path = "/api/core/download?revision=accepted&opening=open-a"
        with running_editor() as (port, instances):
            self.assert_private(request(port, "POST", "/api/core/open", original, {"Content-Type": demo.DOCX_TYPE}),
                                200, {"opening": "open-a", "revision": "original"})
            selection = {"opening": "open-a", "revision": "original", "text": "Source"}
            self.assert_private(self.post_json(port, "selection", selection), 200, {"selection": "selection-a"})
            preview = {"selection": "selection-a", "replacement": "Revised"}
            self.assert_private(self.post_json(port, "preview", preview), 200, {"preview": "preview-a"})
            self.assert_private(request(port, "GET", original_path), 200, original)
            self.assert_private(request(port, "GET", accepted_path), 404, {"error": "Unknown opening or revision."})
            accept = {"opening": "open-a", "revision": "original", "preview": "preview-a"}
            self.assert_private(self.post_json(port, "accept", accept), 200, {"revision": "accepted"})
            self.assert_private(self.post_json(port, "accept", accept), 409, {"error": "Stale revision."})
            [native] = instances
            headers = self.assert_private(request(port, "GET", accepted_path), 200, native.preview_bytes)
            self.assertEqual(demo.DOCX_TYPE, headers["Content-Type"])
            self.assertEqual('attachment; filename="proposal.docx"', headers["Content-Disposition"])
            self.assertEqual(str(len(native.preview_bytes)), headers["Content-Length"])
            self.assert_private(request(port, "HEAD", accepted_path), 200, b"")
            self.assert_private(request(port, "GET", original_path), 200, original)
            self.assertEqual([
                ("open", original), ("selection", selection), ("preview", preview),
                ("download", "open-a", "original"), ("download", "open-a", "accepted"),
                ("accept", accept), ("accept", accept), ("download", "open-a", "accepted"),
                ("download", "open-a", "accepted"), ("download", "open-a", "original"),
            ], native.calls)
            with running_editor() as (second_port, second_instances):
                self.assert_private(request(second_port, "GET", original_path), 404)
                self.assertIsNot(native, second_instances[0])

    def test_core_is_private_to_the_bound_loopback_origin(self):
        with running_editor() as (port, instances):
            for extra in (
                {"Host": f"not-local.invalid:{port}", "Origin": f"http://not-local.invalid:{port}"},
                {"Host": f"127.0.0.1:{port + 1}"},
                {"Origin": "null"},
                {"Origin": f"http://127.0.0.1:{port + 1}"},
                {"Sec-Fetch-Site": "cross-site"},
            ):
                with self.subTest(extra=extra):
                    self.assert_private(request(
                        port, "GET", "/api/core/download?opening=open-a&revision=original", headers=extra
                    ), 403)
                    self.assert_private(request(
                        port, "POST", "/api/core/open", b"document", {"Content-Type": demo.DOCX_TYPE, **extra}
                    ), 403)
            self.assertEqual([], instances[0].calls)

    def test_rejects_ambiguous_or_oversized_requests_before_native_calls(self):
        with running_editor() as (port, instances):
            path = "/api/core/preview"
            for payload in (
                b"null", b"[]", b'{"text":"\xff"}', b'{"text":1,"text":2}',
                b'{"range":{"start":1,"start":2}}', b'{"text":NaN}',
            ):
                with self.subTest(payload=payload):
                    self.assert_private(request(port, "POST", path, payload, {"Content-Type": "application/json"}), 400)
            self.assert_private(request(port, "POST", path + "?opening=extra", b"{}",
                                        {"Content-Type": "application/json"}), 400)
            for route, media_type, limit in (
                (path, "application/json", demo.MAX_JSON),
                ("/api/core/open", demo.DOCX_TYPE, demo.MAX_DOCX),
            ):
                self.assert_private(request(port, "POST", route, b"", {"Content-Type": "text/plain"}), 415)
                self.assert_private(request(port, "POST", route, b"", {
                    "Content-Type": media_type, "Content-Length": str(limit + 1),
                }), 413)
            for query in (
                "", "?opening=open-a", "?opening=open-a&opening=open-b", "?opening=a&%6fpening=b",
                "?opening=a&revision=r&revision=r", "?opening=a&revision=", "?opening=a&unknown=x",
                "?opening=a&revision=%ff", "?opening=a&revision=%", "?opening=a&revision=" + "x" * 2048,
            ):
                with self.subTest(query=query[:80]):
                    self.assert_private(request(port, "GET", "/api/core/download" + query), 400)
            headers = self.assert_private(request(port, "GET", path), 405)
            self.assertEqual("POST", headers["Allow"])
            headers = self.assert_private(request(port, "POST", "/api/core/download", b""), 405)
            self.assertEqual("GET, HEAD", headers["Allow"])
            self.assert_private(request(port, "POST", "/api/core/missing", b""), 404)
            self.assertEqual([], instances[0].calls)

    def test_unavailable_native_does_not_impair_plain_editor(self):
        with running_editor(core_import_error=ModuleNotFoundError("private package path")) as (port, instances):
            self.assertEqual([], instances)
            error = {"error": "Native DOCX editing is unavailable."}
            self.assert_private(request(port, "POST", "/api/core/open", b"raw", {"Content-Type": demo.DOCX_TYPE}),
                                503, error)
            self.assert_private(request(port, "GET", "/api/core/download?opening=a&revision=r"), 503, error)
            self.assert_private(request(port, "GET", "/api/sample"), 200, demo.SAMPLE)
            self.assert_private(request(port, "GET", "/api/rewrite/status"), 200, {"mode": "example"})

    def test_installed_native_accept_download_matches_reviewed_digest(self):
        document = Document()
        document.add_paragraph("🌱 old")
        document.sections[0].header.paragraphs[0].text = "Keep header."
        original = demo.document_bytes(document)
        with patch.dict(os.environ, {}, clear=True):
            server = demo.make_server(0)
        with serving(server) as port:
            opened = request(port, "POST", "/api/core/open", original, {"Content-Type": demo.DOCX_TYPE})
            if opened[0] == 503:
                self.skipTest("Optional native rocx editor not installed.")
            self.assert_private(opened, 200)
            model = opened[2]
            opening = {"opening": model["opening"], "revision": model["revision"]}
            selected = self.post_json(port, "selection", {
                **opening, "sourceSha256": model["sourceSha256"], "row": model["rows"][0]["id"],
                "start": 2, "end": 5, "expectedOld": "old",
            })
            self.assert_private(selected, 200)
            proposal = self.post_json(port, "preview", {**selected[2], "replacement": "new"})
            self.assert_private(proposal, 200)
            self.assertEqual(("old", "new"), (proposal[2]["before"], proposal[2]["after"]))
            accept = {**opening, "preview": proposal[2]["preview"], "outputSha256": proposal[2]["outputSha256"]}
            accepted = self.post_json(port, "accept", accept)
            self.assert_private(accepted, 200)
            self.assert_private(self.post_json(port, "accept", accept), 409)
            endpoint = "/api/core/download?"
            downloaded = request(port, "GET", endpoint + urlencode({**opening, "revision": accepted[2]["revision"]}))
            self.assert_private(downloaded, 200)
            self.assert_private(request(port, "GET", endpoint + urlencode(opening)), 200, original)
        edited = downloaded[2]
        self.assertEqual(proposal[2]["outputSha256"], sha256(edited).hexdigest())
        readback = Document(BytesIO(edited))
        self.assertEqual("🌱 new", readback.paragraphs[0].text)
        self.assertEqual("Keep header.", readback.sections[0].header.paragraphs[0].text)


if __name__ == "__main__":
    unittest.main()
