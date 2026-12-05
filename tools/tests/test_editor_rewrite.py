"""Exercise selection rewrites over loopback, without any real AI service."""

import json
import os
import unittest
from contextlib import contextmanager, redirect_stderr
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import StringIO
from threading import Event, Thread
from unittest.mock import patch

from tools import editor_rewrite, serve_editor_demo


@contextmanager
def running(server):
    with server:
        thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.01})
        thread.start()
        try:
            yield server.server_port
        finally:
            server.shutdown()
            thread.join()


def editor(env=None):
    with patch.dict(os.environ, env or {}, clear=True):
        return running(serve_editor_demo.make_server(0))


def provider(reply):
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format, *args):
            pass

        def do_POST(self):
            data = self.rfile.read(int(self.headers["Content-Length"]))
            requests.append((self.path, self.headers.get("Authorization"), json.loads(data)))
            status, headers, body = reply()
            self.send_response(status)
            self.send_header("Content-Length", str(len(body)))
            for key, value in headers.items():
                self.send_header(key, value)
            try:
                self.end_headers()
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass  # Timeout test closes before the mock replies.

    return running(ThreadingHTTPServer(("127.0.0.1", 0), Handler)), requests


def config(port, **extra):
    return {"ROCX_AI_BASE_URL": f"http://127.0.0.1:{port}/v1/", "ROCX_AI_MODEL": "mock", **extra}


def request(port, method, path, body=None, headers=None):
    connection = HTTPConnection("127.0.0.1", port, timeout=3)
    try:
        connection.request(method, path, body, headers or {})
        response = connection.getresponse()
        data = response.read()
        if response.headers.get_content_type() == "application/json":
            data = json.loads(data)
        return response.status, response.headers, data
    finally:
        connection.close()


def rewrite(port, text="Original.", instruction="Make it concise."):
    return request(port, "POST", "/api/rewrite", json.dumps({"text": text, "instruction": instruction}),
                   {"Content-Type": "application/json", "Origin": f"http://127.0.0.1:{port}",
                    "Sec-Fetch-Site": "same-origin"})


def completion(content, reason="stop"):
    return json.dumps({"choices": [{"message": {"content": content}, "finish_reason": reason}]}).encode()


class EditorRewriteTests(unittest.TestCase):
    def test_example_is_offline_deterministic_and_never_changes_sample(self):
        with editor() as port, patch.object(editor_rewrite.RewriteService, "complete") as complete:
            self.assertEqual((200, {"mode": "example"}), request(port, "GET", "/api/rewrite/status")[::2])
            before = request(port, "GET", "/api/sample")[2]
            text = before["paragraphs"][0]
            status, headers, proposal = rewrite(port, text)
            self.assertEqual(200, status)
            self.assertEqual("no-store", headers["Cache-Control"])
            self.assertEqual({
                "mode": "example",
                "replacement": "Maple Branch proposes a free seed library with a six-week spring pilot. "
                               "Visitors can take up to three packets without a library card.",
            }, proposal)
            self.assertEqual(proposal, rewrite(port, text, "A different instruction")[2])
            passage = "At the end of the pilot"
            self.assertTrue(before["paragraphs"][3].startswith(passage))
            self.assertEqual({"mode": "example", "replacement": "After the pilot"},
                             rewrite(port, passage, "Make this passage more concise.")[2])
            self.assertEqual({"mode": "example", "replacement": "Already concise."},
                             rewrite(port, "Already concise.")[2])
            self.assertEqual(before, request(port, "GET", "/api/sample")[2])
            complete.assert_not_called()

    def test_mode_is_fixed_at_server_start(self):
        with editor() as example_port, editor(config(32123)) as provider_port:
            with patch.dict(os.environ, config(32124), clear=True):
                self.assertEqual({"mode": "example"}, request(example_port, "GET", "/api/rewrite/status")[2])
            with patch.dict(os.environ, {}, clear=True):
                self.assertEqual({"mode": "provider"}, request(provider_port, "GET", "/api/rewrite/status")[2])

    def test_provider_receives_only_selected_text_and_instruction_after_post(self):
        upstream, calls = provider(lambda: (200, {}, completion("Café 🌱 seed swap.")))
        with upstream as provider_port, editor(config(provider_port, ROCX_AI_API_KEY="fake-test-key")) as port:
            self.assertEqual((200, {"mode": "provider"}), request(port, "GET", "/api/rewrite/status")[::2])
            self.assertEqual(200, request(port, "GET", "/api/sample")[0])
            self.assertEqual([], calls)
            data = {"text": "The selected passage 🌱 only.", "instruction": "Make it concise."}
            self.assertEqual((200, {"mode": "provider", "replacement": "Café 🌱 seed swap."}),
                             rewrite(port, **data)[::2])
        [(path, authorization, payload)] = calls
        self.assertEqual("/v1/chat/completions", path)
        self.assertEqual("Bearer fake-test-key", authorization)
        self.assertEqual("mock", payload["model"])
        self.assertFalse(payload["stream"])
        self.assertGreater(payload["max_tokens"], 0)
        system, user = payload["messages"]
        self.assertEqual("system", system["role"])
        self.assertEqual("user", user["role"])
        self.assertEqual(data, json.loads(user["content"]))
        self.assertNotIn(serve_editor_demo.SAMPLE["title"], json.dumps(payload))

    def test_invalid_body_and_browser_boundary_never_send(self):
        upstream, calls = provider(lambda: (200, {}, completion("Edited.")))
        with upstream as provider_port, editor(config(provider_port)) as port:
            body = b'{"text":"Selected.","instruction":"Shorten."}'
            headers = {"Content-Type": "application/json"}
            for bad_headers in (
                {"Host": f"rebound.invalid:{port}", "Origin": f"http://rebound.invalid:{port}"},
                {"Host": "127.0.0.1"},
                {"Host": f"localhost:{port}"},
                {"Origin": "https://foreign.invalid"},
                {"Origin": f"http://127.0.0.1:{port + 1}"},
                {"Origin": "null"},
                {"Sec-Fetch-Site": "same-site"},
                {"Sec-Fetch-Site": "cross-site"},
            ):
                with self.subTest(headers=bad_headers):
                    self.assertEqual(403, request(port, "POST", "/api/rewrite", body, headers | bad_headers)[0])
                    self.assertEqual(403, request(port, "GET", "/api/rewrite/status", headers=bad_headers)[0])
            for content_type in ("text/plain", "application/x-www-form-urlencoded", "multipart/form-data"):
                self.assertEqual(415, request(port, "POST", "/api/rewrite", body, {"Content-Type": content_type})[0])
            self.assertEqual(415, request(port, "POST", "/api/rewrite", body)[0])
            connection = HTTPConnection("127.0.0.1", port, timeout=3)
            try:
                connection.putrequest("GET", "/api/rewrite/status")  # Adds the correct Host.
                connection.putheader("Host", f"rebound.invalid:{port}")
                connection.endheaders()
                self.assertEqual(403, connection.getresponse().status)
            finally:
                connection.close()
            status, response_headers, _ = request(port, "OPTIONS", "/api/rewrite")
            self.assertEqual(501, status)
            self.assertNotIn("Access-Control-Allow-Origin", response_headers)
            for invalid in (
                b"null", b"{", b'"\xff"', b'{"text":"x","text":"y","instruction":"a"}',
                b'{"text":"x","instruction":"a","document":"other data"}',
                b'{"text":"x"}', b'{"text":1,"instruction":"a"}',
                b'{"text":"\\ud800","instruction":"a"}', b'{"text":"x","instruction":" "}',
                b'{"text":"x\\ny","instruction":"a"}',
                json.dumps({"text": "x", "instruction": "y" * (editor_rewrite.MAX_INSTRUCTION + 1)}),
                json.dumps({"text": "x" * (editor_rewrite.MAX_TEXT + 1), "instruction": "y"}),
            ):
                with self.subTest(body=invalid[:50]):
                    self.assertEqual(400, request(port, "POST", "/api/rewrite", invalid, headers)[0])
            self.assertEqual(413, request(port, "POST", "/api/rewrite",
                                         b" " * (editor_rewrite.MAX_BODY + 1), headers)[0])
            self.assertEqual([], calls)
            self.assertEqual(200, rewrite(port)[0])
            self.assertIsNone(calls[0][1])

    def test_invalid_configuration_fails_closed_without_leaking_values(self):
        for env in (
            {"ROCX_AI_MODEL": "mock"},
            {"ROCX_AI_BASE_URL": "https://provider.invalid/v1"},
            {"ROCX_AI_API_KEY": "secret-marker"},
            config(12345, ROCX_AI_API_KEY="secret-marker\r\nHeader: injected"),
            *(config(12345, ROCX_AI_BASE_URL=url) for url in (
                "http://provider.invalid/v1", "file:///tmp/v1",
                "https://secret-marker@provider.invalid/v1", "https://provider.invalid/v1?secret-marker",
                "https://provider.invalid/v1#secret-marker", "https://provider.invalid:bad/v1",
            )),
        ):
            with self.subTest(config=tuple(env)), self.assertRaises(editor_rewrite.ConfigurationError) as error:
                editor(env)
            self.assertNotIn("secret-marker", str(error.exception))

    def test_provider_errors_and_redirects_are_not_exposed_or_followed(self):
        destination, redirected = provider(lambda: (200, {}, completion("Unexpected.")))
        with destination as destination_port:
            replies = iter((
                (307, {"Location": f"http://127.0.0.1:{destination_port}/redirect"}, b"private-redirect"),
                (429, {}, b"private-error"),
                (200, {}, b"private-invalid-json"),
                (200, {}, b" " * (editor_rewrite.MAX_REPLY + 1)),
                (200, {}, completion("x" * (editor_rewrite.MAX_TEXT + 1))),
                (200, {}, completion("Unfinished", "length")),
                (200, {}, completion("\0")),
                (200, {}, completion("Two\u2028paragraphs")),
            ))
            upstream, calls = provider(lambda: next(replies))
            stderr = StringIO()
            with redirect_stderr(stderr), upstream as provider_port, editor(
                config(provider_port, ROCX_AI_API_KEY="fake-test-key")
            ) as port:
                for _ in range(8):
                    self.assertEqual((502, {"error": "The rewrite provider could not return a suggestion."}),
                                     rewrite(port, "private-selected-text")[::2])
                request(port, "GET", "/api/rewrite/status?private-query")
            self.assertEqual(8, len(calls))
            self.assertEqual([], redirected)
            self.assertEqual("", stderr.getvalue())

    def test_provider_deadline(self):
        release = Event()
        replied = Event()

        def delayed_reply():
            release.wait(3)
            replied.set()
            return 200, {}, completion("Too late.")

        upstream, calls = provider(delayed_reply)
        with upstream as provider_port, editor(config(provider_port)) as port:
            try:
                with patch.object(editor_rewrite, "PROVIDER_TIMEOUT", 0.3):
                    self.assertEqual((504, {"error": "The rewrite provider timed out."}), rewrite(port)[::2])
                self.assertEqual(1, len(calls))
                self.assertFalse(replied.is_set())
            finally:
                release.set()


if __name__ == "__main__":
    unittest.main()
