"""Exercise the LanguageTool client against a local HTTP stand-in."""

import json
from contextlib import contextmanager, suppress
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Event, Thread
from unittest import TestCase
from unittest.mock import patch
from urllib.parse import parse_qs

from tools import language_client as lt


@contextmanager
def upstream(respond):
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            fields = parse_qs(self.rfile.read(int(self.headers["Content-Length"])).decode("ascii"))
            requests.append((self.path, self.headers.get_content_type(), fields))
            status, headers, body = respond()
            self.send_response(status)
            self.send_header("Content-Length", str(len(body)))
            for name, value in headers.items():
                self.send_header(name, value)
            with suppress(BrokenPipeError, ConnectionResetError):  # Timeout test disconnects.
                self.end_headers()
                self.wfile.write(body)

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        origin = f"http://127.0.0.1:{server.server_port}"
        thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True)
        thread.start()
        try:
            with patch.dict("os.environ", {"ROCX_LANGUAGETOOL_URL": origin}):
                yield origin, requests
        finally:
            server.shutdown()
            thread.join()


def response(*matches, language="en-US"):
    body = {"language": {"code": language}, "matches": matches, "software": {"version": "private"}}
    return 200, {"Content-Type": "application/json"}, json.dumps(body).encode("utf-8")


class LanguageClientTests(TestCase):
    def test_posts_encoded_form_and_projects_only_browser_fields(self):
        text = "🌱 &+ café"
        match = {
            "offset": 6, "length": 4, "message": "Correction",
            "replacements": [{"value": "coffee", "details": "internal"}, {"value": ""}],
            "context": {"text": text}, "rule": {"id": "internal"}, "sentence": text,
        }
        with upstream(lambda: response(match, language="en-GB")) as (_, requests):
            with patch.dict("os.environ", {
                "http_proxy": "http://127.0.0.1:1", "all_proxy": "http://127.0.0.1:1", "no_proxy": "",
            }):
                self.assertEqual(lt.check(text, "en-GB"), {
                    "language": "en-GB",
                    "matches": [{"offset": 6, "length": 4, "message": "Correction", "replacements": ["coffee", ""]}],
                })
            self.assertEqual(requests, [
                ("/v2/check", "application/x-www-form-urlencoded", {"text": [text], "language": ["en-GB"]}),
            ])

    def test_default_origin_is_loopback_and_failure_is_not_retried(self):
        with patch.dict("os.environ", clear=True), patch.object(
            lt, "HTTPConnection", side_effect=OSError("private connection details")
        ) as connect:
            with self.assertRaisesRegex(lt.LanguageToolUnavailable, "^The proofreading service is unavailable"):
                lt.check("private document text", "en-US")
            connect.assert_called_once_with("127.0.0.1", 8081, timeout=lt.IO_TIMEOUT)

    def test_invalid_text_is_rejected_before_connecting(self):
        with patch.object(lt, "HTTPConnection") as connect:
            for text in (None, " \t ", "\ud800"):
                with self.subTest(text=text), self.assertRaises(ValueError):
                    lt.check(text, "en-US")
            for text in ("x" * 20001, "🌱" * 10000 + "x"):
                with self.subTest(codepoints=len(text)), self.assertRaises(lt.TextTooLong):
                    lt.check(text, "en-US")
            connect.assert_not_called()

    def test_rejects_redirects_and_upstream_errors(self):
        for status in (307, 429, 502):
            with self.subTest(status=status), upstream(
                lambda: (status, {"Location": "/do-not-follow"}, b"private upstream error")
            ) as (_, requests):
                with self.assertRaisesRegex(lt.LanguageToolUnavailable, "^The proofreading service is unavailable"):
                    lt.check("private document text", "en-US")
                self.assertEqual([path for path, *_ in requests], ["/v2/check"])

    def test_invalid_origins_do_not_connect(self):
        for value in ("", "file:///etc/passwd", "http://user@localhost", "http://127.0.0.1/v2",
                      "http://127.0.0.1?private", "http://127.0.0.1:99999"):
            with self.subTest(value=value), patch.dict("os.environ", {"ROCX_LANGUAGETOOL_URL": value}), \
                    patch.object(lt, "HTTPConnection") as connect:
                with self.assertRaises(lt.LanguageToolUnavailable):
                    lt.check("text", "en-US")
                connect.assert_not_called()

    def test_rejects_unusable_responses(self):
        match = {"offset": 2, "length": 1, "message": "Correction", "replacements": []}
        for reply in (
            response(language="de-DE"),
            response(dict(match, offset=1)),  # inside the astral character
            response(dict(match, offset=False)),
            response(dict(match, length=2)),  # beyond end of text
            response(dict(match, replacements=[{"value": 0}])),
            response(dict(match, message="\ud800")),
            (200, {}, b"private non-JSON error"),
            (200, {}, b" " * 512 + response()[2]),
        ):
            with self.subTest(reply=reply), upstream(lambda: reply), patch.object(lt, "MAX_RESPONSE", 512):
                with self.assertRaises(lt.LanguageToolUnavailable):
                    lt.check("🌱x", "en-US")

    def test_socket_timeout_releases_slot(self):
        ready, release = Event(), Event()

        def respond():
            ready.set()
            release.wait(2)
            return response()

        with upstream(respond) as (_, requests):
            try:
                with patch.object(lt, "IO_TIMEOUT", 0.1), self.assertRaises(lt.LanguageToolUnavailable):
                    lt.check("text", "en-US")
                self.assertTrue(ready.is_set())
            finally:
                release.set()
            self.assertEqual(lt.check("retry", "en-US"), {"matches": [], "language": "en-US"})
            self.assertEqual(len(requests), 2)

    def test_concurrent_check_is_rejected_without_a_second_request(self):
        started, release = Event(), Event()
        results = []

        def respond():
            started.set()
            release.wait(2)
            return response()

        with upstream(respond) as (_, requests):
            worker = Thread(target=lambda: results.append(lt.check("first", "en-US")))
            worker.start()
            try:
                self.assertTrue(started.wait(2))
                with self.assertRaisesRegex(lt.LanguageToolUnavailable, "busy"):
                    lt.check("second", "en-US")
            finally:
                release.set()
                worker.join(timeout=2)
            self.assertEqual(results, [{"matches": [], "language": "en-US"}])
            self.assertEqual(len(requests), 1)
