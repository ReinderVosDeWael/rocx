"""Bounded local state for preserving DOCX edits, backed only by rocx edits.

The HTTP caller owns request-size and origin checks. Handles and revisions are
process-local; only explicit library saves write package bytes to disk.
"""

from collections import deque
from dataclasses import dataclass, field
from hashlib import sha256
from importlib import import_module
from io import BytesIO
import re
from secrets import token_urlsafe
from threading import Lock
from time import monotonic
from xml.etree import ElementTree as ET
from zipfile import BadZipFile, ZIP_DEFLATED, ZIP_STORED, ZipFile
from zlib import error as ZlibError

try:
    from rocx.editor import BodyParagraph, BodyTable, ImportedDocument, TextInsertion, TextRangeEdit
except ImportError:
    ImportedDocument = None


def _optional_native_adapter(name):
    if ImportedDocument is not None:
        try:
            return import_module(f".{name}" if __package__ else name, __package__)
        except ImportError:
            pass
    return None


webapp_formatting = _optional_native_adapter("webapp_formatting")
webapp_paragraph_format = _optional_native_adapter("webapp_paragraph_format")
webapp_tracked_edits = _optional_native_adapter("webapp_tracked_edits")
webapp_toolbar = _optional_native_adapter("webapp_toolbar")
webapp_history = _optional_native_adapter("webapp_history")


MAX_DOCX = 2 * 1024 * 1024
MAX_EXPANDED = 4 * 1024 * 1024
MAX_PARTS = 2048
MAX_ROWS = 2000
MAX_ROW_TEXT = 128 * 1024  # Total projected scalars per opening.
MAX_PASSAGE = 16 * 1024
MAX_TRACKED_AUTHOR = 256
MAX_OPENINGS = 4
MAX_EDITED_REVISIONS = 2  # In addition to the original.
MAX_UNDO = 2
MAX_SELECTIONS = 16
MAX_PREVIEWS = 4
OPEN_TTL = 30 * 60
SELECTION_TTL = 2 * 60
PREVIEW_TTL = 5 * 60
_W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
_OFFICE_DOCUMENT = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"
_MAIN = "word/document.xml"
_TITLE_STYLE = "Title"
_NATIVE_ERRORS = (ValueError, OSError, KeyError)
# Stricter than core's XML character check: this slice is single-line text.
_INVALID_TEXT = re.compile(r"[\x00-\x1f\x85\u2028\u2029\ud800-\udfff\ufffe\uffff]")
_LINE_BREAK = re.compile(r"[\r\n\x85\u2028\u2029]")
_WRITE_PROBE = "x"  # Never encoded or committed.
_SHA256 = re.compile(r"[0-9a-f]{64}")
_STYLES = ("Normal", "Heading1", "Heading2", "Heading3")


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
                    style.get(_W + "val") == _TITLE_STYLE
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


def _stage_write(doc, paragraph, old, text):
    try:
        if old == text:
            # Still ask native core to validate ownership/protected ranges.
            if old:
                doc.preview([], text_ranges=[TextRangeEdit(paragraph.anchor, 0, len(old), old)])
            else:
                doc.preview([], text_insertions=[TextInsertion(paragraph.anchor, 0, _WRITE_PROBE)])
            return None
        # Keep the longest common prefix and non-overlapping suffix out of
        # the edit so their existing runs and formatting need not be rewritten.
        start, end, new_end = 0, len(old), len(text)
        prefix_limit = min(end, new_end)
        while start < prefix_limit and old[start] == text[start]:
            start += 1
        while start < end and start < new_end and old[end - 1] == text[new_end - 1]:
            end -= 1
            new_end -= 1
        replacement = text[start:new_end]
        if start == end:
            staged = doc.preview([], text_insertions=[TextInsertion(paragraph.anchor, start, replacement)])
        else:
            staged = doc.preview([], text_ranges=[TextRangeEdit(paragraph.anchor, start, end, replacement)])
        return staged.to_docx()
    except _NATIVE_ERRORS:
        if not old:
            raise CoreEditError(422, "This empty paragraph has unsupported markup or is in a protected range.") from None
        raise CoreEditError(422, "Direct writing requires a plain, unprotected body paragraph.") from None


def _write_candidates(doc, body, slots):
    """Check native text ownership without encoding any preview bytes."""
    probes = [
        (slot, TextInsertion(body[slot].anchor, 0, _WRITE_PROBE))
        for slot in slots
        if body[slot].layout.get("style_id") != _TITLE_STYLE and not _INVALID_TEXT.search(body[slot].text)
    ]
    pending = [probes] if probes else []
    writable = set()
    while pending:
        group = pending.pop()
        try:
            # Ordinary documents need one native pass; isolate rejected
            # targets only when a batch contains unsupported markup.
            doc.preview([], text_insertions=[edit for _, edit in group])
        except _NATIVE_ERRORS:
            if len(group) > 1:
                middle = len(group) // 2
                pending.extend((group[:middle], group[middle:]))
        else:
            writable.update(slot for slot, _ in group)
    return writable


def _new_handle():
    return token_urlsafe(24)


def _fields(payload, *keys, optional=()):
    required = set(keys)
    if type(payload) is not dict or not required <= payload.keys() <= required.union(optional):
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
    body_index: int
    scalar_length: int | None  # Placeholder labels are not document text.
    slot: int | None
    write_candidate: bool
    formatting: dict

    def model(self, row_id):
        return {
            **self.formatting,
            "id": row_id,
            "text": self.text,
            "candidate": self.slot is not None and bool(self.text),
            "writeCandidate": self.write_candidate,
        }


@dataclass(frozen=True)
class _Projection:
    rows: dict[str, _Row]
    catalog: dict


def _describe(inspect, *args):
    """Unsupported optional metadata must not prevent the base projection."""
    try:
        return inspect(*args)
    except (ImportError, ValueError):
        return {}


def _project(data):
    leading_title = _leading_title(data)
    doc, body = _native_open(data)
    if len(body) > MAX_ROWS:
        raise CoreEditError(413, "DOCX has too many body blocks.")
    projected = []
    total = 0
    for slot, block in enumerate(body):
        eligible, scalar_length = None, None
        if isinstance(block, BodyParagraph):
            text = block.text
            scalar_length = len(text)
            if not block.has_opaque_content and not (slot == 0 and leading_title):
                eligible = slot
        elif isinstance(block, BodyTable):
            text = "[Table — read-only]"
        else:
            text = "[Unsupported body block — read-only]"
        total += len(text)
        if total > MAX_ROW_TEXT:
            raise CoreEditError(413, "DOCX projection exceeds the text limit.")
        projected.append((text, eligible, scalar_length))
    slots = [slot for _, slot, _ in projected if slot is not None]
    write_candidates = _write_candidates(doc, body, slots)
    formats = _describe(webapp_formatting.describe_rows, data, slots) if webapp_formatting else {}
    paragraphs, paragraph_catalog = {}, {}
    if webapp_paragraph_format:
        paragraphs = _describe(webapp_paragraph_format.describe_paragraphs, data, slots)
        paragraph_catalog = _describe(webapp_paragraph_format.describe_document, data)
    toolbar_rows, toolbar_catalog = {}, {}
    if webapp_toolbar:
        toolbar_rows = _describe(webapp_toolbar.describe_rows, data, list(range(len(projected))))
        toolbar_catalog = _describe(webapp_toolbar.describe_document, data)
    rows = {
        _new_handle(): _Row(text, index, scalar_length, slot, slot in write_candidates, {
            **toolbar_rows.get(index, {}), **paragraphs.get(slot, {}), **formats.get(slot, {}),
        })
        for index, (text, slot, scalar_length) in enumerate(projected)
    }
    return _Projection(rows, {**toolbar_catalog, **paragraph_catalog})


def _changed_snapshot(source, data):
    if data == source.data:
        return source, None
    if len(data) > MAX_DOCX:
        raise CoreEditError(413, "Edited DOCX exceeds the output limit.")
    # Reviewable/committable snapshots must reopen under our limits.
    return _Revision(data, sha256(data).hexdigest()), _project(data)


@dataclass
class _Opening:
    original: str
    head: str
    expires: float
    revisions: dict[str, _Revision]
    projection: _Projection
    undo: deque[_Revision] = field(default_factory=lambda: deque(maxlen=MAX_UNDO))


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
    projection: _Projection | None


def _remember(records, key, record, limit):
    if len(records) == limit:
        del records[next(iter(records))]
    records[key] = record


class CoreEdits:
    """Keep the original, a bounded download cache and a bounded undo stack.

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

    def _publish(self, opening_id, opening, output, projection, *, undo=False, force=False):
        if opening.expires <= monotonic():
            raise _stale()
        current = opening.revisions[opening.head]
        changed = output.data != current.data
        # Explicit restores rebind identical bytes without adding an undo step.
        if not changed and not force:
            return
        if undo:
            opening.undo.pop()
        elif changed:
            opening.undo.append(current)
        if len(opening.revisions) == MAX_EDITED_REVISIONS + 1:
            oldest = next(key for key in opening.revisions if key != opening.original)
            del opening.revisions[oldest]
        opening.head = _new_handle()
        opening.revisions[opening.head] = output
        opening.projection = projection
        self._invalidate_reviews(opening_id)

    @staticmethod
    def _model(opening_id, opening):
        return {
            "opening": opening_id,
            "revision": opening.head,
            "originalRevision": opening.original,
            "sourceSha256": opening.revisions[opening.head].digest,
            "rows": [row.model(row_id) for row_id, row in opening.projection.rows.items()],
            "catalog": opening.projection.catalog,
            "canUndo": bool(opening.undo),
        }

    @staticmethod
    def _validate_package_size(data):
        if not isinstance(data, bytes):
            raise CoreEditError(400, "Expected DOCX bytes.")
        if len(data) > MAX_DOCX:
            raise CoreEditError(413, "DOCX exceeds the upload limit.")

    def _open_locked(self, original, current):
        projection = _project(current)
        opening_id, original_id = _new_handle(), _new_handle()
        revisions = {original_id: _Revision(original, sha256(original).hexdigest())}
        head = original_id
        if current != original:
            head = _new_handle()
            revisions[head] = _Revision(current, sha256(current).hexdigest())
        opening = _Opening(original_id, head, monotonic() + OPEN_TTL, revisions, projection)
        _remember(self._openings, opening_id, opening, MAX_OPENINGS)
        self._sweep()
        return self._model(opening_id, opening)

    def open(self, data: bytes) -> dict:
        self._validate_package_size(data)
        if ImportedDocument is None:
            raise CoreEditError(503, "The native rocx editor is unavailable.")
        with self._lock:
            self._sweep()
            return self._open_locked(data, data)

    def save_to_library(self, library, payload) -> dict:
        _fields(payload, "opening", "revision", "sourceSha256", "document", "base", "name", "requestId")
        opening_id, revision = payload["opening"], payload["revision"]
        _handle(opening_id)
        _handle(revision)
        _digest(payload["sourceSha256"])
        with self._lock:
            self._sweep()
            opening = self._head(opening_id, revision)
            current = opening.revisions[opening.head]
            if current.digest != payload["sourceSha256"]:
                raise _stale()
            return library.save(
                document=payload["document"], base=payload["base"], name=payload["name"],
                request_id=payload["requestId"], original=opening.revisions[opening.original].data,
                data=current.data,
            )

    def open_from_library(self, library, payload) -> dict:
        _fields(payload, "document")
        with self._lock:
            self._sweep()
            meta, original, current = library.load(payload["document"])
            self._validate_package_size(original)
            self._validate_package_size(current)
            return {"model": self._open_locked(original, current), "saved": meta}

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
            row = opening.projection.rows.get(row_id)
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
        _fields(payload, "selection", "replacement", optional=("trackedAuthor",))
        key, replacement = payload["selection"], payload["replacement"]
        _handle(key)
        _passage(replacement)
        author = None
        if "trackedAuthor" in payload:
            author = payload["trackedAuthor"]
            if (
                not isinstance(author, str) or not 1 <= len(author) <= MAX_TRACKED_AUTHOR
                or not author.strip() or _INVALID_TEXT.search(author)
            ):
                raise CoreEditError(422, "Tracked edits require a bounded, single-line author name.")
        with self._lock:
            self._sweep()
            selected = self._selections.get(key)
            if selected is None:
                raise _stale()
            opening = self._head(selected.opening, selected.revision)
            source = opening.revisions[selected.revision]
            data = source.data
            if author is not None:
                if webapp_tracked_edits is None:
                    raise CoreEditError(503, "Tracked edits are unavailable.")
                try:
                    data = webapp_tracked_edits.propose(
                        source.data, selected.slot, selected.start, selected.end, selected.old, replacement, author,
                    )
                except _NATIVE_ERRORS:
                    raise CoreEditError(422, "rocx does not support tracking this replacement.") from None
            else:
                doc, body = _native_open(source.data)
                staged = _stage(doc, body[selected.slot], selected.start, selected.end, replacement)
                if replacement != selected.old:
                    try:
                        data = staged.to_docx()
                    except _NATIVE_ERRORS:
                        raise CoreEditError(422, "rocx could not encode the reviewed edit.") from None
            output, projection = _changed_snapshot(source, data)
            now = monotonic()
            if min(opening.expires, selected.expires) <= now:
                raise _stale()
            token = _new_handle()
            preview = _Preview(selected.opening, selected.revision, now + PREVIEW_TTL, output, projection)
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
            if preview.projection is not None:
                self._publish(opening_id, opening, preview.output, preview.projection)
            else:
                del self._previews[key]
            return self._model(opening_id, opening)

    def write(self, payload) -> dict:
        _fields(payload, "opening", "revision", "sourceSha256", "row", "expectedOld", "text")
        opening_id, revision, row_id = (payload[key] for key in ("opening", "revision", "row"))
        for handle in (opening_id, revision, row_id):
            _handle(handle)
        _digest(payload["sourceSha256"])
        old, text = payload["expectedOld"], payload["text"]
        if any(not isinstance(value, str) or len(value) > MAX_ROW_TEXT for value in (old, text)):
            raise CoreEditError(422, "Expected bounded paragraph text.")
        with self._lock:
            self._sweep()
            opening = self._head(opening_id, revision)
            source = opening.revisions[revision]
            row = opening.projection.rows.get(row_id)
            if source.digest != payload["sourceSha256"] or row is None or row.text != old:
                raise _stale()
            if row.scalar_length is None:
                raise CoreEditError(422, "This row is read-only for direct writing.")
            doc, body = _native_open(source.data)
            paragraph = body[row.body_index]
            if not isinstance(paragraph, BodyParagraph) or paragraph.text != old:
                raise _stale()
            if _LINE_BREAK.search(old) or any(inline.kind == "break" for inline in paragraph.inline_items):
                raise CoreEditError(422, "Paragraphs with embedded breaks are read-only for direct writing.")
            if row.slot is None or paragraph.layout.get("style_id") == _TITLE_STYLE:
                raise CoreEditError(422, "This row is read-only for direct writing.")
            if _LINE_BREAK.search(text):
                raise CoreEditError(422, "Splitting DOCX paragraphs is not supported; use single-line text.")
            if _INVALID_TEXT.search(old) or _INVALID_TEXT.search(text):
                raise CoreEditError(422, "Direct writing requires single-line XML text without tabs.")
            data = _stage_write(doc, paragraph, old, text)
            if opening.expires <= monotonic():
                raise _stale()
            if data is not None:
                output, projection = _changed_snapshot(source, data)
                if projection is not None:
                    self._publish(opening_id, opening, output, projection)
            return self._model(opening_id, opening)

    def format(self, payload) -> dict:
        _fields(payload, "opening", "revision", "sourceSha256", "row", "start", "end", "kind", "value")
        opening_id, revision, row_id = (payload[key] for key in ("opening", "revision", "row"))
        for handle in (opening_id, revision, row_id):
            _handle(handle)
        _digest(payload["sourceSha256"])
        start, end, kind, value = (payload[key] for key in ("start", "end", "kind", "value"))
        adapter = webapp_formatting
        toolbar = False
        if kind == "style":
            if not isinstance(value, str) or value not in _STYLES:
                raise CoreEditError(422, "Unsupported paragraph style.")
        elif kind in ("bold", "italic"):
            if type(value) is not bool:
                raise CoreEditError(422, "Expected a boolean format value.")
        elif kind in ("paragraphStyle", "createStyle", "spacing"):
            adapter = webapp_paragraph_format
        elif isinstance(kind, str) and webapp_toolbar is not None and kind in webapp_toolbar.KINDS:
            adapter = webapp_toolbar
            toolbar = True
        else:
            raise CoreEditError(422, "Unsupported format kind.")
        if type(start) is not int or type(end) is not int or not 0 <= start <= end:
            raise CoreEditError(422, "Expected an ordered scalar range.")
        if kind in ("bold", "italic") and start == end:
            raise CoreEditError(422, "Expected a nonempty scalar range.")
        with self._lock:
            self._sweep()
            opening = self._head(opening_id, revision)
            source = opening.revisions[revision]
            row = opening.projection.rows.get(row_id)
            if source.digest != payload["sourceSha256"] or row is None:
                raise _stale()
            if adapter is None:
                raise CoreEditError(503, "Requested formatting is unavailable.")
            slot = row.slot
            if toolbar and (row.scalar_length is not None or kind == "objectTools"):
                slot = row.body_index
            if slot is None or end > (row.scalar_length or 0) or (
                kind in ("bold", "italic", "style") and not row.formatting.get("formatCandidate")
            ):
                raise CoreEditError(422, "Formatting target is read-only or the range is invalid.")
            try:
                data = adapter.apply(source.data, slot, start, end, kind, value)
            except ImportError:
                raise CoreEditError(503, "Requested formatting is unavailable.") from None
            except ValueError:
                raise CoreEditError(422, "rocx does not support formatting this target.") from None
            if opening.expires <= monotonic():
                raise _stale()
            output, projection = _changed_snapshot(source, data)
            if projection is not None:
                self._publish(opening_id, opening, output, projection)
            return self._model(opening_id, opening)

    def undo(self, payload) -> dict:
        _fields(payload, "opening", "revision")
        opening_id, revision = payload["opening"], payload["revision"]
        for handle in (opening_id, revision):
            _handle(handle)
        with self._lock:
            self._sweep()
            opening = self._head(opening_id, revision)
            if opening.undo:
                output = opening.undo[-1]
                self._publish(opening_id, opening, output, _project(output.data), undo=True)
            return self._model(opening_id, opening)

    def history(self, payload) -> dict:
        if webapp_history is None:
            raise CoreEditError(503, "Revision history is unavailable.")
        with self._lock:
            self._sweep()
            return webapp_history.list_history(self, payload)

    def restore(self, payload) -> dict:
        if webapp_history is None:
            raise CoreEditError(503, "Revision restore is unavailable.")
        with self._lock:
            self._sweep()
            return webapp_history.restore(self, payload)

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
