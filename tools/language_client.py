"""Send proofreading requests only to the operator's LanguageTool HTTP service."""

import json
import os
from contextlib import closing
from http.client import HTTPConnection, HTTPException, HTTPSConnection
from threading import BoundedSemaphore
from urllib.parse import urlencode, urlsplit


DEFAULT_ORIGIN = "http://127.0.0.1:8081"
LANGUAGES = ("en-US", "en-GB", "de-DE")
MAX_TEXT = 20_000  # UTF-16 code units, as in the browser
MAX_RESPONSE = 2 * 1024 * 1024
IO_TIMEOUT = 25  # seconds of socket inactivity
_CHECK_SLOT = BoundedSemaphore(1)


class TextTooLong(ValueError):
    """The passage exceeded the UTF-16 API cap."""


class LanguageToolUnavailable(RuntimeError):
    """No usable result; never includes upstream details or document text."""


def _text_boundaries(text):
    if not isinstance(text, str) or not text.strip():
        raise ValueError("Expected nonblank document text.")
    if len(text) > MAX_TEXT:
        raise TextTooLong
    offset = 0
    boundaries = {offset}
    for char in text:
        codepoint = ord(char)
        if 0xD800 <= codepoint <= 0xDFFF:
            raise ValueError("Expected valid Unicode document text.")
        offset += 1 + (codepoint > 0xFFFF)
        if offset > MAX_TEXT:
            raise TextTooLong
        boundaries.add(offset)
    return boundaries


def _connection():
    origin = os.environ.get("ROCX_LANGUAGETOOL_URL", DEFAULT_ORIGIN)
    if any(ord(char) <= 32 or ord(char) == 127 or char in "\\?#" for char in origin):
        raise ValueError
    url = urlsplit(origin)
    port = url.port
    if (
        url.scheme not in ("http", "https") or not url.hostname
        or "@" in url.netloc or url.netloc.endswith(":") or port == 0
        or url.path not in ("", "/")
    ):
        raise ValueError
    connect = HTTPSConnection if url.scheme == "https" else HTTPConnection
    return connect(url.hostname, port, timeout=IO_TIMEOUT)


def _read_matches(raw, language, boundaries):
    result = json.loads(raw)
    if result["language"]["code"] != language or not isinstance(result["matches"], list):
        raise ValueError
    matches = []
    for match in result["matches"]:
        start, length, message = match["offset"], match["length"], match["message"]
        if (
            type(start) is not int or type(length) is not int or length < 0
            or start not in boundaries or start + length not in boundaries
            or not isinstance(message, str) or not isinstance(match["replacements"], list)
        ):
            raise ValueError
        replacements = [item["value"] for item in match["replacements"]]
        if not all(isinstance(item, str) for item in replacements):
            raise ValueError
        # Reject unpaired surrogates even if escaped in otherwise valid JSON.
        message.encode("utf-8")
        for replacement in replacements:
            replacement.encode("utf-8")
        matches.append({
            "offset": start, "length": length, "message": message, "replacements": replacements,
        })
    return {"matches": matches, "language": language}


def check(text, language):
    """Return browser-safe matches with UTF-16 offsets from the configured service."""
    if language not in LANGUAGES:
        raise ValueError("Choose a supported proofreading language.")
    boundaries = _text_boundaries(text)
    if not _CHECK_SLOT.acquire(blocking=False):
        raise LanguageToolUnavailable("The proofreading service is busy. Try again shortly.")
    try:
        body = urlencode({"text": text, "language": language}).encode("ascii")
        # Direct connections never consult proxy env vars or follow redirects.
        with closing(_connection()) as conn:
            conn.request("POST", "/v2/check", body, {
                "Content-Type": "application/x-www-form-urlencoded; charset=utf-8",
                "Accept": "application/json",
            })
            with conn.getresponse() as response:
                if response.status != 200:
                    raise ValueError
                raw = response.read(MAX_RESPONSE + 1)
                if len(raw) > MAX_RESPONSE or response.length not in (None, 0):
                    raise ValueError
        return _read_matches(raw, language, boundaries)
    except (OSError, HTTPException, ValueError, KeyError, TypeError, RecursionError):
        raise LanguageToolUnavailable("The proofreading service is unavailable. Try again shortly.") from None
    finally:
        _CHECK_SLOT.release()
