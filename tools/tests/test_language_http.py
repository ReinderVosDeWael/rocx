"""The browser submits only bounded text to the editor's proofreading route."""
from contextlib import closing, redirect_stderr, redirect_stdout
from http.client import HTTPConnection
from io import StringIO
import json
from socket import socket
from threading import Thread
from unittest import TestCase
from unittest.mock import patch

from tools.serve_editor_demo import make_server
from tools.tests.test_language_client import response as upstream_response, upstream


class LanguageHttpTests(TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = make_server(0)
        thread = Thread(target=cls.server.serve_forever, daemon=True)
        thread.start()
        cls.addClassCleanup(cls.server.server_close)
        cls.addClassCleanup(thread.join)
        cls.addClassCleanup(cls.server.shutdown)

    def send(self, payload, origin=None, path="/api/language/check"):
        connection = HTTPConnection("127.0.0.1", self.server.server_port, timeout=5)
        try:
            headers = {"Content-Type": "application/json"}
            if origin:
                headers["Origin"] = origin
            connection.request("POST", path, json.dumps(payload), headers)
            response = connection.getresponse()
            self.assertEqual(response.getheader("Cache-Control"), "no-store")
            return response.status, json.loads(response.read())
        finally:
            connection.close()

    def test_invalid_requests_do_not_reach_checker(self):
        with upstream(upstream_response) as (_, requests):
            valid = {"text": "test", "language": "en-US"}
            self.assertEqual(self.send(valid, "https://example.org")[0], 403)
            self.assertEqual(self.send(dict(valid, language="other"))[0], 400)
            self.assertEqual(self.send(dict(valid, text="\ud800"))[0], 400)
            self.assertEqual(self.send(dict(valid, text="x" * 20001))[0], 413)
            self.assertEqual(self.send(dict(valid, text="🌱" * 10001))[0], 413)
            self.assertEqual(self.send(dict(valid, url="https://example.org"))[0], 400)
            self.assertEqual(self.send(valid, path="/api/language/check?url=https://example.org")[0], 400)
            self.assertEqual(requests, [])

    def test_passage_at_utf16_cap_reaches_service_and_returns_browser_shape(self):
        text = "🌱" * 9999 + "xy"
        match = {"offset": 19998, "length": 2, "message": "Check word", "replacements": [{"value": "ok"}]}
        with upstream(lambda: upstream_response(match, language="de-DE")) as (_, requests):
            self.assertEqual(self.send({"text": text, "language": "de-DE"}), (200, {
                "language": "de-DE",
                "matches": [{"offset": 19998, "length": 2, "message": "Check word", "replacements": ["ok"]}],
            }))
            self.assertEqual(requests, [
                ("/v2/check", "application/x-www-form-urlencoded", {"text": [text], "language": ["de-DE"]}),
            ])

    def test_server_runtime_is_not_a_browser_asset(self):
        with closing(HTTPConnection("127.0.0.1", self.server.server_port)) as connection:
            for path in ("/tools/vendor/languagetool.zip", "/languagetool-commandline.jar"):
                connection.request("GET", path)
                response = connection.getresponse()
                self.assertEqual(response.status, 404)
                response.read()

    def test_unavailable_checker_is_transient_and_other_routes_work(self):
        payload = {"text": "private document text", "language": "en-GB"}
        with socket() as unavailable:
            unavailable.bind(("127.0.0.1", 0))  # Reserve a port without accepting connections.
            origin = f"http://127.0.0.1:{unavailable.getsockname()[1]}"
            with patch.dict("os.environ", {"ROCX_LANGUAGETOOL_URL": origin}):
                self.assertEqual(self.send(payload), (503, {
                    "error": "The proofreading service is unavailable. Try again shortly.",
                }))
                with closing(HTTPConnection("127.0.0.1", self.server.server_port, timeout=5)) as connection:
                    connection.request("GET", "/api/sample")
                    response = connection.getresponse()
                    self.assertEqual(response.status, 200)
                    self.assertTrue(json.loads(response.read())["paragraphs"])
        with upstream(lambda: upstream_response(language="en-GB")):
            self.assertEqual(self.send(payload), (200, {"language": "en-GB", "matches": []}))

    def test_upstream_error_is_not_forwarded(self):
        logs = StringIO()
        with upstream(lambda: (500, {}, b"private service error")), redirect_stdout(logs), redirect_stderr(logs):
            self.assertEqual(self.send({"text": "private document text", "language": "en-US"}), (503, {
                "error": "The proofreading service is unavailable. Try again shortly.",
            }))
        self.assertNotIn("private", logs.getvalue())
