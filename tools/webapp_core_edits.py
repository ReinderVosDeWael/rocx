"""Bounded local state for reviewed replacements, backed only by rocx edits.

The HTTP caller owns request-size and origin checks. Handles and revisions are
process-local; nothing is written to disk or sent to a provider.
"""

from dataclasses import dataclass
from hashlib import sha256
from io import BytesIO
import re
from secrets import token_urlsafe
from threading import Lock
from time import monotonic
from xml.etree import ElementTree as ET
from zipfile import BadZipFile, ZIP_DEFLATED, ZIP_STORED, ZipFile
from zlib import error as ZlibError

try:
    from rocx.editor import BodyParagraph, BodyTable, ImportedDocument, TextRangeEdit
except ImportError:
    ImportedDocument = None


MAX_DOCX = 2 * 1024 * 1024
MAX_EXPANDED = 4 * 1024 * 1024
MAX_PARTS = 2048
MAX_ROWS = 2000
MAX_ROW_TEXT = 128 * 1024  # Total projected scalars per opening.
MAX_PASSAGE = 16 * 1024
MAX_OPENINGS = 4
MAX_EDITED_REVISIONS = 2  # In addition to the original.
MAX_SELECTIONS = 16
MAX_PREVIEWS = 4
OPEN_TTL = 30 * 60
SELECTION_TTL = 2 * 60
PREVIEW_TTL = 5 * 60
_W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
_OFFICE_DOCUMENT = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"
_MAIN = "word/document.xml"
_NATIVE_ERRORS = (ValueError, OSError, KeyError)
# Stricter than core's XML character check: this slice is single-line text.
_INVALID_TEXT = re.compile(r"[\x00-\x1f\x85\u2028\u2029\ud800-\udfff\ufffe\uffff]")
_SHA256 = re.compile(r"[0-9a-f]{64}")


class CoreEditError(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status
        self.message = message


class _NoDTD(ET.TreeBuilder):
    def doctype(self, name, pubid, system):
        raise ValueError("DTD is not allowed")


def _leading_title(data):
    """Bound the package envelope and read only metadata absent from doc.body.

    Restrict this slice to an unambiguous conventional main part. Never derive
    row text, slot indexes, edit eligibility, or edit output from this XML.
    """
    try:
        with ZipFile(BytesIO(data)) as archive:
            members = archive.infolist()
            if (
                len(members) > MAX_PARTS
                or len({member.filename.lower() for member in members}) != len(members)
                or sum(member.file_size for member in members) > MAX_EXPANDED
                or any(
                    member.flag_bits & 1
                    or member.compress_type not in {ZIP_STORED, ZIP_DEFLATED}
                    for member in members
                )
            ):
                raise ValueError("Unsupported DOCX ZIP envelope")

            def xml(name):
                parser = ET.XMLParser(target=_NoDTD())
                return ET.fromstring(archive.read(name), parser=parser)

            (main,) = [rel for rel in xml("_rels/.rels") if rel.get("Type") == _OFFICE_DOCUMENT]
            if (
                main.get("TargetMode", "Internal") != "Internal"
                or main.get("Target") not in {_MAIN, "/" + _MAIN}
            ):
                raise ValueError("Unsupported DOCX main part")
            root = xml(_MAIN)
            (body,) = root.findall(_W + "body")
            first = next((child for child in body if child.tag != _W + "sectPr"), None)
            return (
                first is not None
                and first.tag == _W + "p"
                and any(
                    style.get(_W + "val") == "Title"
                    for style in first.findall(f"{_W}pPr/{_W}pStyle")
                )
            )
    except (BadZipFile, ET.ParseError, LookupError, OSError, ValueError, EOFError, RuntimeError, ZlibError):
        raise CoreEditError(422, "Unsupported DOCX package; no preserving edit available.") from None


def _native_open(data):
    if ImportedDocument is None:
        raise CoreEditError(503, "The native rocx editor is unavailable.")
    try:
        doc = ImportedDocument.open(data)
        return doc, doc.body
    except _NATIVE_ERRORS:
        raise CoreEditError(422, "rocx cannot open this DOCX for preserving edits.") from None


def _stage(doc, paragraph, start, end, replacement):
    try:
        edit = TextRangeEdit(paragraph.anchor, start, end, replacement)
        return doc.preview([], text_ranges=[edit])
    except _NATIVE_ERRORS:
        raise CoreEditError(422, "rocx does not support editing this range.") from None


def _new_handle():
    return token_urlsafe(24)


def _fields(payload, *keys):
    if type(payload) is not dict or payload.keys() != set(keys):
        raise CoreEditError(400, "Unexpected request fields.")


def _handle(value):
    if not isinstance(value, str) or not 1 <= len(value) <= 64:
        raise CoreEditError(400, "Invalid handle.")


def _digest(value):
    if not isinstance(value, str) or not _SHA256.fullmatch(value):
        raise CoreEditError(400, "Invalid SHA-256 digest.")


def _passage(value):
    if not isinstance(value, str) or len(value) > MAX_PASSAGE or _INVALID_TEXT.search(value):
        raise CoreEditError(422, "Passage must be bounded, single-line XML text.")


def _stale():
    return CoreEditError(409, "Opening, revision, or review is no longer current.")


@dataclass(frozen=True)
class _Revision:
    data: bytes
    digest: str


@dataclass(frozen=True)
class _Row:
    text: str
    slot: int | None


def _project(data):
    leading_title = _leading_title(data)
    _, body = _native_open(data)
    if len(body) > MAX_ROWS:
        raise CoreEditError(413, "DOCX has too many body blocks.")
    rows = {}
    total = 0
    for slot, block in enumerate(body):
        eligible = None
        if isinstance(block, BodyParagraph):
            text = block.text
            if text and not block.has_opaque_content and not (slot == 0 and leading_title):
                eligible = slot
        elif isinstance(block, BodyTable):
            text = "[Table — read-only]"
        else:
            text = "[Unsupported body block — read-only]"
        total += len(text)
        if total > MAX_ROW_TEXT:
            raise CoreEditError(413, "DOCX projection exceeds the text limit.")
        rows[_new_handle()] = _Row(text, eligible)
    return rows


@dataclass
class _Opening:
    original: str
    head: str
    expires: float
    revisions: dict[str, _Revision]
    rows: dict[str, _Row]


@dataclass(frozen=True)
class _Selection:
    opening: str
    revision: str
    expires: float
    slot: int
    start: int
    end: int
    old: str


@dataclass(frozen=True)
class _Preview:
    opening: str
    revision: str
    expires: float
    output: _Revision
    rows: dict[str, _Row] | None


def _remember(records, key, record, limit):
    if len(records) == limit:
        del records[next(iter(records))]
    records[key] = record


class CoreEdits:
    """Keep the original and a bounded FIFO of exact accepted revisions.

    Opening/selection/preview lifetimes are fixed, not extended on access.
    Eviction is oldest-first. A single lock bounds concurrent native work and
    makes head validation and publication atomic for the local demo.
    """

    def __init__(self):
        self._lock = Lock()
        self._openings = {}
        self._selections = {}
        self._previews = {}

    def _sweep(self):
        now = monotonic()
        for key in [key for key, opening in self._openings.items() if opening.expires <= now]:
            del self._openings[key]
        for records in (self._selections, self._previews):
            for key in [
                key for key, record in records.items()
                if record.expires <= now or record.opening not in self._openings
            ]:
                del records[key]

    def _invalidate_reviews(self, opening):
        for records in (self._selections, self._previews):
            for key in [key for key, record in records.items() if record.opening == opening]:
                del records[key]

    def _head(self, opening_id, revision):
        opening = self._openings.get(opening_id)
        if opening is None or opening.head != revision:
            raise _stale()
        return opening

    @staticmethod
    def _model(opening_id, opening):
        return {
            "opening": opening_id,
            "revision": opening.head,
            "sourceSha256": opening.revisions[opening.head].digest,
            "rows": [
                {"id": row_id, "text": row.text, "candidate": row.slot is not None}
                for row_id, row in opening.rows.items()
            ],
        }

    def open(self, data: bytes) -> dict:
        if not isinstance(data, bytes):
            raise CoreEditError(400, "Expected DOCX bytes.")
        if len(data) > MAX_DOCX:
            raise CoreEditError(413, "DOCX exceeds the upload limit.")
        if ImportedDocument is None:
            raise CoreEditError(503, "The native rocx editor is unavailable.")
        with self._lock:
            self._sweep()
            rows = _project(data)
            opening_id, revision = _new_handle(), _new_handle()
            opening = _Opening(
                revision, revision, monotonic() + OPEN_TTL,
                {revision: _Revision(data, sha256(data).hexdigest())}, rows,
            )
            _remember(self._openings, opening_id, opening, MAX_OPENINGS)
            self._sweep()
            return self._model(opening_id, opening)

    def selection(self, payload) -> dict:
        _fields(payload, "opening", "revision", "sourceSha256", "row", "start", "end", "expectedOld")
        opening_id, revision, row_id = (payload[key] for key in ("opening", "revision", "row"))
        for value in (opening_id, revision, row_id):
            _handle(value)
        _digest(payload["sourceSha256"])
        start, end, old = payload["start"], payload["end"], payload["expectedOld"]
        _passage(old)
        if type(start) is not int or type(end) is not int or not 0 <= start < end:
            raise CoreEditError(422, "Expected a nonempty original scalar range.")
        with self._lock:
            self._sweep()
            opening = self._head(opening_id, revision)
            source = opening.revisions[revision]
            row = opening.rows.get(row_id)
            if source.digest != payload["sourceSha256"] or row is None:
                raise _stale()
            if row.slot is None or end > len(row.text) or row.text[start:end] != old:
                raise CoreEditError(422, "Selection is read-only or does not match the original range.")
            doc, body = _native_open(source.data)
            _stage(doc, body[row.slot], start, end, old)
            now = monotonic()
            if opening.expires <= now:
                raise _stale()
            key = _new_handle()
            selected = _Selection(opening_id, revision, now + SELECTION_TTL, row.slot, start, end, old)
            _remember(self._selections, key, selected, MAX_SELECTIONS)
            return {"selection": key}

    def preview(self, payload) -> dict:
        _fields(payload, "selection", "replacement")
        key, replacement = payload["selection"], payload["replacement"]
        _handle(key)
        _passage(replacement)
        with self._lock:
            self._sweep()
            selected = self._selections.get(key)
            if selected is None:
                raise _stale()
            opening = self._head(selected.opening, selected.revision)
            source = opening.revisions[selected.revision]
            doc, body = _native_open(source.data)
            staged = _stage(doc, body[selected.slot], selected.start, selected.end, replacement)
            rows = None
            output = source
            if replacement != selected.old:
                try:
                    data = staged.to_docx()
                except _NATIVE_ERRORS:
                    raise CoreEditError(422, "rocx could not encode the reviewed edit.") from None
                if len(data) > MAX_DOCX:
                    raise CoreEditError(413, "Edited DOCX exceeds the output limit.")
                output = _Revision(data, sha256(data).hexdigest())
                # A reviewable preview must also be reopenable under our limits.
                rows = _project(data)
            now = monotonic()
            if min(opening.expires, selected.expires) <= now:
                raise _stale()
            token = _new_handle()
            preview = _Preview(selected.opening, selected.revision, now + PREVIEW_TTL, output, rows)
            _remember(self._previews, token, preview, MAX_PREVIEWS)
            return {
                "preview": token, "outputSha256": output.digest,
                "before": selected.old, "after": replacement,
            }

    def accept(self, payload) -> dict:
        _fields(payload, "opening", "revision", "preview", "outputSha256")
        opening_id, revision, key = (payload[name] for name in ("opening", "revision", "preview"))
        for value in (opening_id, revision, key):
            _handle(value)
        _digest(payload["outputSha256"])
        with self._lock:
            self._sweep()
            opening = self._head(opening_id, revision)
            preview = self._previews.get(key)
            if (
                preview is None
                or (preview.opening, preview.revision) != (opening_id, revision)
                or preview.output.digest != payload["outputSha256"]
            ):
                raise _stale()
            if preview.rows is not None:
                if len(opening.revisions) == MAX_EDITED_REVISIONS + 1:
                    oldest = next(key for key in opening.revisions if key != opening.original)
                    del opening.revisions[oldest]
                opening.head = _new_handle()
                opening.revisions[opening.head] = preview.output
                opening.rows = preview.rows
                self._invalidate_reviews(opening_id)
            else:
                del self._previews[key]
            return self._model(opening_id, opening)

    def download(self, opening, revision) -> bytes:
        _handle(opening)
        _handle(revision)
        with self._lock:
            self._sweep()
            state = self._openings.get(opening)
            saved = state.revisions.get(revision) if state else None
            if saved is None:
                raise CoreEditError(404, "Committed revision is unavailable.")
            return saved.data
