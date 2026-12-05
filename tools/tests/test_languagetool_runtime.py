"""Provisioning checks and opt-in integration with the real HTTP service."""

from contextlib import redirect_stderr
import hashlib
from io import BytesIO, StringIO
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from http.client import HTTPConnection
from pathlib import Path
from types import SimpleNamespace
from urllib.error import URLError
from urllib.parse import urlencode
from unittest.mock import Mock, patch
from zipfile import ZipFile

from tools import languagetool_runtime as lt


LAUNCHER = Path(lt.__file__).resolve()
ARCHIVE = os.environ.get("ROCX_LANGUAGETOOL_TEST_ARCHIVE")


class DownloadResponse(BytesIO):
    status = 200

    def geturl(self):
        return lt.DOWNLOAD_URL


class ProvisioningTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.cache = self.root / "cache"
        self.archive = self.root / "languagetool.zip"
        self.network = self.enterContext(patch.object(
            lt, "urlopen", side_effect=AssertionError("Network not expected"),
        ))
        self.enterContext(patch.dict(os.environ, {"ROCX_LANGUAGETOOL_ARCHIVE": ""}))

    def pin_test_zip(self, extra_member=None, *, members=None):
        if members is None:
            members = ("languagetool-server.jar", "libs/languagetool-core.jar", "COPYING.txt")
        with ZipFile(self.archive, "w") as zipped:
            for name in members:
                zipped.writestr(f"{lt.DIST_NAME}/{name}", name)
            if extra_member:
                zipped.writestr(extra_member, b"outside expected ZIP root")
        original = self.archive.read_bytes()
        self.enterContext(patch.multiple(
            lt, ARCHIVE_SIZE=len(original), ARCHIVE_SHA256=hashlib.sha256(original).hexdigest(),
        ))
        return original

    def test_prepares_verified_archive_and_reuses_cache_offline(self):
        self.pin_test_zip()
        with patch.dict(os.environ, {"ROCX_LANGUAGETOOL_ARCHIVE": str(self.archive)}):
            dist = lt.prepare(self.cache, offline=True)
        self.assertEqual((dist / "COPYING.txt").read_text(), "COPYING.txt")
        self.assertTrue((dist / "languagetool-server.jar").is_file())
        self.archive.unlink()
        self.assertEqual(lt.prepare(self.cache, offline=True), dist)
        self.assertEqual(lt.prepare(self.cache), dist)
        self.network.assert_not_called()
        self.assertEqual(list(self.cache.iterdir()), [dist])

    def test_same_size_wrong_sha256_is_not_extracted(self):
        original = self.pin_test_zip()
        self.archive.write_bytes(b"?" + original[1:])
        with self.assertRaisesRegex(lt.LanguageToolError, "SHA-256"):
            lt.prepare(self.cache, archive=self.archive)
        self.assertEqual(list(self.cache.iterdir()), [])

    def test_verified_archive_cannot_extract_outside_distribution(self):
        self.pin_test_zip(f"{lt.DIST_NAME}/../escape.txt")
        with self.assertRaisesRegex(lt.LanguageToolError, "Unexpected entry"):
            lt.prepare(self.cache, archive=self.archive, offline=True)
        self.assertEqual(list(self.cache.iterdir()), [])

    def test_missing_offline_source_does_not_download(self):
        with self.assertRaisesRegex(lt.LanguageToolError, "offline ZIP"):
            lt.prepare(self.cache, offline=True)
        self.network.assert_not_called()

    def test_read_timeout_restarts_partial_archive_and_verifies_fresh_bytes(self):
        original = self.pin_test_zip()
        partial = DownloadResponse()
        partial.read1 = Mock(side_effect=[original[:10], TimeoutError("stalled read")])
        self.network.side_effect = [partial, DownloadResponse(original)]
        with redirect_stderr(StringIO()) as log:
            dist = lt.prepare(self.cache)
        self.assertIn("retrying once", log.getvalue())
        self.assertEqual(self.network.call_count, 2)
        self.assertEqual((dist / "COPYING.txt").read_text(), "COPYING.txt")
        self.assertEqual(list(self.cache.iterdir()), [dist])

    def test_timeout_uses_one_retry_and_leaves_no_installed_cache(self):
        self.network.side_effect = URLError(TimeoutError("stalled connection"))
        with redirect_stderr(StringIO()), self.assertRaisesRegex(lt.LanguageToolError, "stalled connection"):
            lt.prepare(self.cache)
        self.assertEqual(self.network.call_count, 2)
        self.assertEqual(list(self.cache.iterdir()), [])

    def test_retry_keeps_original_deadline_and_does_not_publish_after_expiration(self):
        original = self.pin_test_zip()
        self.network.side_effect = [TimeoutError("stalled read"), DownloadResponse(original)]
        clock = SimpleNamespace(monotonic=Mock(side_effect=[0, 0, 590, 590, 599, 600]))
        with patch.object(lt, "time", clock), redirect_stderr(StringIO()), self.assertRaisesRegex(
            lt.LanguageToolError, "download timed out",
        ):
            lt.prepare(self.cache)
        self.assertEqual([call.kwargs["timeout"] for call in self.network.call_args_list], [30, 10])
        self.assertEqual(list(self.cache.iterdir()), [])

    def test_timeout_does_not_retry_if_original_budget_is_exhausted(self):
        self.network.side_effect = TimeoutError("stalled read")
        clock = SimpleNamespace(monotonic=Mock(side_effect=[0, 0, 600]))
        with patch.object(lt, "time", clock), self.assertRaisesRegex(lt.LanguageToolError, "stalled read"):
            lt.prepare(self.cache)
        self.network.assert_called_once()
        self.assertEqual(list(self.cache.iterdir()), [])

    def test_network_integrity_rejections_are_not_retried(self):
        original = self.pin_test_zip()
        for data in (b"?" + original[1:], original[:-1], original + b"?"):
            with self.subTest(length=len(data)):
                self.network.reset_mock()
                self.network.side_effect = [DownloadResponse(data)]
                with self.assertRaisesRegex(lt.LanguageToolError, "size/SHA-256"):
                    lt.prepare(self.cache)
                self.network.assert_called_once()
                self.assertEqual(list(self.cache.iterdir()), [])

    def test_incomplete_status_or_insecure_redirect_is_not_retried(self):
        original = self.pin_test_zip()
        incomplete = DownloadResponse(original)
        incomplete.status = 206
        insecure = DownloadResponse(original)
        insecure.geturl = Mock(return_value="http://example.test/download.zip")
        for response in (incomplete, insecure):
            self.network.reset_mock()
            self.network.side_effect = [response]
            with self.assertRaisesRegex(lt.LanguageToolError, "over HTTPS"):
                lt.prepare(self.cache)
            self.network.assert_called_once()
            self.assertEqual(list(self.cache.iterdir()), [])

    def test_verified_zip_without_runtime_layout_is_not_retried(self):
        original = self.pin_test_zip(members=("COPYING.txt",))
        self.network.side_effect = [DownloadResponse(original)]
        with self.assertRaisesRegex(lt.LanguageToolError, "expected runtime layout"):
            lt.prepare(self.cache)
        self.network.assert_called_once()
        self.assertEqual(list(self.cache.iterdir()), [])


def local_request(port, path, *, form=None):
    connection = HTTPConnection("127.0.0.1", port, timeout=25)
    try:
        if form is None:
            connection.request("GET", path)
        else:
            connection.request(
                "POST", path, urlencode(form),
                {"Content-Type": "application/x-www-form-urlencoded"},
            )
        response = connection.getresponse()
        return response.status, dict(response.headers), response.read()
    finally:
        connection.close()


@unittest.skipUnless(ARCHIVE, "set ROCX_LANGUAGETOOL_TEST_ARCHIVE to the official ZIP")
class StandaloneHTTPServerTests(unittest.TestCase):
    def test_readiness_check_limits_warm_requests_and_shutdown(self):
        with tempfile.TemporaryDirectory() as cache, tempfile.TemporaryFile() as output:
            with socket.socket() as reserved:
                reserved.bind(("127.0.0.1", 0))
                port = reserved.getsockname()[1]
            proc = subprocess.Popen(
                [sys.executable, "-B", str(LAUNCHER), "serve", "--port", str(port),
                 "--cache-dir", cache, "--offline", "--archive", ARCHIVE],
                stdout=output, stderr=subprocess.STDOUT,
            )
            try:
                languages = self.wait_for_languages(proc, output, port)
                supported = {item["longCode"] for item in languages}
                self.assertTrue({"en-US", "en-GB", "de-DE"} <= supported)
                # The foreground process is the JVM, not a Python supervisor.
                if Path("/proc/self/exe").exists():
                    self.assertEqual(Path(os.readlink(f"/proc/{proc.pid}/exe")).name, "java")
                    connections = Path("/proc/net/tcp").read_text().splitlines()[1:]
                    listeners = {
                        row.split()[1].split(":")[0] for row in connections
                        if row.split()[3] == "0A" and int(row.split()[1].split(":")[1], 16) == port
                    }
                    self.assertEqual(listeners, {"0100007F"})  # 127.0.0.1
                status, _, info = local_request(port, "/v2/info")
                self.assertEqual(status, 200)
                self.assertEqual(json.loads(info)["software"]["version"], "6.6")
                for language, text, error, replacement in [
                    ("en-US", "😀 This are a test.", "This are", "This is"),
                    ("en-GB", "😀 This are a test.", "This are", "This is"),
                    ("de-DE", "😀 Das ist ein Beispeil.", "Beispeil", "Beispiel"),
                    ("en-US", "😀 This are a test.", "This are", "This is"),
                ]:
                    with self.subTest(language=language, text=text):
                        status, headers, body = local_request(port, "/v2/check", form={
                            "text": text, "language": language, "inputLogging": "no",
                        })
                        self.assertEqual(status, 200, body)
                        self.assertNotIn("access-control-allow-origin", {k.lower() for k in headers})
                        result = json.loads(body)
                        self.assertEqual(result["language"]["code"], language)
                        offset = len(text[:text.index(error)].encode("utf-16-le")) // 2
                        self.assertTrue(any(
                            item["offset"] == offset and item["length"] == len(error)
                            and replacement in [entry["value"] for entry in item["replacements"]]
                            for item in result["matches"]
                        ), result)
                        self.assertIsNone(proc.poll())
                status, _, _ = local_request(port, "/v2/check", form={
                    "text": "x" * 20_001, "language": "en-US", "inputLogging": "no",
                })
                self.assertGreaterEqual(status, 400)
            finally:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=10)
                    raise
            with self.assertRaises(ConnectionRefusedError):
                local_request(port, "/v2/languages")
            output.seek(0)
            logs = output.read()
            self.assertNotIn(b"This are a test.", logs)
            self.assertNotIn(b"Das ist ein Beispeil.", logs)

    def wait_for_languages(self, proc, output, port):
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline and proc.poll() is None:
            try:
                status, _, body = local_request(port, "/v2/languages")
            except ConnectionRefusedError:
                time.sleep(0.1)
            else:
                self.assertEqual(status, 200, body)
                return json.loads(body)
        output.seek(0)
        self.fail(f"LanguageTool did not become ready; status={proc.poll()}: {output.read()!r}")


if __name__ == "__main__":
    unittest.main()
