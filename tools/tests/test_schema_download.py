"""Pinned schema acquisition retries transport failures without relaxing integrity."""

import hashlib
import io
import unittest
from unittest.mock import call, patch
from urllib.error import HTTPError, URLError

from tools import validate_ooxml as schemas


class SchemaDownloadTests(unittest.TestCase):
    url = "https://example.test/specification"
    payload = b"pinned specification"
    digest = hashlib.sha256(payload).hexdigest()

    def get(self):
        return schemas.specification_payload("ecma", self.url, self.digest)

    def test_retries_transient_network_and_http_errors(self):
        with (
            patch.object(schemas, "urlopen", side_effect=[
                URLError("Network is unreachable"),
                HTTPError(self.url, 503, "Unavailable", None, None),
                io.BytesIO(self.payload),
            ]) as get,
            patch.object(schemas.time, "sleep") as sleep,
        ):
            self.assertEqual(self.get(), self.payload)
            self.assertEqual(get.call_args_list, [call(self.url, timeout=45)] * 3)
            self.assertEqual(sleep.call_args_list, [call(1), call(4)])

    def test_fails_after_bounded_attempts(self):
        with (
            patch.object(schemas, "urlopen", side_effect=TimeoutError("read timed out")) as get,
            patch.object(schemas.time, "sleep") as sleep,
        ):
            with self.assertRaisesRegex(schemas.ValidationError, "Cannot download ecma.*read timed out"):
                self.get()
            self.assertEqual(get.call_count, 3)
            self.assertEqual(sleep.call_count, 2)

    def test_neither_retries_nor_accepts_permanent_http_error_or_wrong_digest(self):
        with patch.object(schemas.time, "sleep") as sleep:
            with patch.object(schemas, "urlopen", side_effect=HTTPError(self.url, 404, "Not Found", None, None)) as get:
                with self.assertRaisesRegex(schemas.ValidationError, "Cannot download ecma.*404"):
                    self.get()
                get.assert_called_once()
            with patch.object(schemas, "urlopen", return_value=io.BytesIO(b"wrong payload")) as get:
                with self.assertRaisesRegex(schemas.ValidationError, "specification download changed"):
                    self.get()
                get.assert_called_once()
            sleep.assert_not_called()
