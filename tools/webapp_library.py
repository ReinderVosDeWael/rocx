"""Single-user SQLite storage for the local editor.

The database path is trusted service configuration; its parent must exist.
Document names and IDs are database values, never filesystem paths.
"""

from contextlib import closing
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import sqlite3
from uuid import uuid4


MAX_DOCX = 2 * 1024 * 1024  # Same per-file limit as the editor's DOCX import.
MAX_NAME_BYTES = 255
MAX_ID_LENGTH = 128
_ID = re.compile(rf"[A-Za-z0-9_-]{{1,{MAX_ID_LENGTH}}}")
_INVALID_NAME = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028\u2029\ud800-\udfff]")
_SCHEMA = """
BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS blobs (
    sha256 TEXT PRIMARY KEY NOT NULL,
    data BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS documents (
    id TEXT PRIMARY KEY NOT NULL,
    original TEXT NOT NULL REFERENCES blobs(sha256),
    head INTEGER NOT NULL REFERENCES revisions(seq)
);
-- Each successful revision is also the durable receipt for its save request.
CREATE TABLE IF NOT EXISTS revisions (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    document TEXT NOT NULL REFERENCES documents(id) DEFERRABLE INITIALLY DEFERRED,
    name TEXT NOT NULL,
    sha256 TEXT NOT NULL REFERENCES blobs(sha256),
    request_id TEXT NOT NULL UNIQUE,
    fingerprint TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS documents_by_head ON documents(head);
COMMIT;
"""
_META = "r.document, r.id, r.name, r.sha256"


class LibraryError(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status
        self.message = message


def _validate_id(value, label):
    if not isinstance(value, str) or not _ID.fullmatch(value):
        raise LibraryError(400, f"Invalid {label}")


def _digest(data, label):
    if not isinstance(data, bytes) or not data:
        raise LibraryError(400, f"{label} must be nonempty bytes")
    if len(data) > MAX_DOCX:
        raise LibraryError(413, f"{label} exceeds the {MAX_DOCX}-byte limit")
    return sha256(data).hexdigest()


def _meta(document, revision, name, digest):
    return {"document": document, "revision": revision, "name": name, "sha256": digest}


class Library:
    def __init__(self, path):
        self._path = Path(path).absolute()
        # Set permissions at creation, not after SQLite has written any data.
        # SQLite's rollback journal inherits the database's permissions.
        try:
            fd = os.open(self._path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        except FileExistsError:
            pass
        else:
            os.close(fd)
        with closing(self._connect()) as db:
            db.executescript(_SCHEMA)

    def _connect(self):
        db = sqlite3.connect(self._path, isolation_level="DEFERRED")
        try:
            db.execute("PRAGMA foreign_keys = ON")
            db.execute("PRAGMA synchronous = FULL")
        except sqlite3.Error:
            db.close()
            raise
        return db

    def save(self, *, document, base, name, request_id, original, data):
        """Create with original bytes, or advance a head without changing its original.

        An exact retry returns its original receipt even after another save.
        Rejected requests do not reserve a request ID.
        """
        _validate_id(request_id, "requestId")
        creating = document is None
        if creating:
            if base is not None:
                raise LibraryError(400, "A new document cannot have a base revision")
        else:
            _validate_id(document, "document")
            _validate_id(base, "base revision")
        if (
            not isinstance(name, str)
            or len(name) > MAX_NAME_BYTES
            or not name.strip()
            or _INVALID_NAME.search(name)
            or len(name.encode("utf-8")) > MAX_NAME_BYTES
        ):
            raise LibraryError(400, "Invalid document name")

        digest = _digest(data, "Document data")
        original_digest = (
            _digest(original, "Original data") if creating or original is not None else None
        )
        payload = json.dumps(
            [document, base, name, original_digest, digest], separators=(",", ":")
        )
        fingerprint = sha256(payload.encode("ascii")).hexdigest()

        with closing(self._connect()) as db, db:
            # Serialize receipt lookup and head compare-and-swap across instances.
            db.execute("BEGIN IMMEDIATE")
            receipt = db.execute(
                f"SELECT {_META}, r.fingerprint FROM revisions AS r WHERE r.request_id = ?",
                (request_id,),
            ).fetchone()
            if receipt is not None:
                if fingerprint != receipt[-1]:
                    raise LibraryError(409, "requestId already used for a different save")
                return _meta(*receipt[:-1])

            if creating:
                document = uuid4().hex
                self._store_blob(db, original_digest, original)
            else:
                head = db.execute(
                    """
                    SELECT d.head, d.original, r.id
                    FROM documents AS d JOIN revisions AS r ON r.seq = d.head
                    WHERE d.id = ?
                    """,
                    (document,),
                ).fetchone()
                if head is None:
                    raise LibraryError(404, "Document not found")
                head_seq, stored_original, head_revision = head
                if base != head_revision:
                    raise LibraryError(409, "Stale base revision")
                if original_digest is not None and original_digest != stored_original:
                    raise LibraryError(409, "Original data cannot be changed")

            self._store_blob(db, digest, data)
            revision = uuid4().hex
            seq = db.execute(
                """
                INSERT INTO revisions(id, document, name, sha256, request_id, fingerprint)
                VALUES (?, ?, ?, ?, ?, ?)
                """,
                (revision, document, name, digest, request_id, fingerprint),
            ).lastrowid
            if creating:
                db.execute(
                    "INSERT INTO documents(id, original, head) VALUES (?, ?, ?)",
                    (document, original_digest, seq),
                )
            else:
                updated = db.execute(
                    "UPDATE documents SET head = ? WHERE id = ? AND head = ?",
                    (seq, document, head_seq),
                )
                if updated.rowcount != 1:
                    raise LibraryError(409, "Stale base revision")
            return _meta(document, revision, name, digest)

    @staticmethod
    def _store_blob(db, digest, data):
        db.execute(
            "INSERT INTO blobs(sha256, data) VALUES (?, ?) ON CONFLICT(sha256) DO NOTHING",
            (digest, data),
        )

    def recent(self):
        """List current metadata newest-save-first, without reading blob data."""
        with closing(self._connect()) as db:
            rows = db.execute(
                f"""
                SELECT {_META} FROM documents AS d
                JOIN revisions AS r ON r.seq = d.head
                ORDER BY d.head DESC
                """
            )
            return {"documents": [_meta(*row) for row in rows]}

    def load(self, document):
        _validate_id(document, "document")
        with closing(self._connect()) as db:
            row = db.execute(
                f"""
                SELECT {_META}, original.data, current.data FROM documents AS d
                JOIN revisions AS r ON r.seq = d.head
                JOIN blobs AS original ON original.sha256 = d.original
                JOIN blobs AS current ON current.sha256 = r.sha256
                WHERE d.id = ?
                """,
                (document,),
            ).fetchone()
            if row is None:
                raise LibraryError(404, "Document not found")
            return _meta(*row[:4]), row[4], row[5]
