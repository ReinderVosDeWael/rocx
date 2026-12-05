"""Single-user PostgreSQL storage for the local editor.

The DSN and its search_path are trusted service configuration. The first
schema on that path must exist; the library creates its tables there.
Document names and IDs are bound database values, never SQL identifiers.
"""

from contextlib import contextmanager
from hashlib import sha256
import json
import re
from uuid import uuid4

import psycopg


MAX_DOCX = 2 * 1024 * 1024  # Same per-file limit as the editor's DOCX import.
MAX_NAME_BYTES = 255
MAX_ID_LENGTH = 128
_ID = re.compile(rf"[A-Za-z0-9_-]{{1,{MAX_ID_LENGTH}}}")
_INVALID_NAME = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028\u2029\ud800-\udfff]")
_SCHEMA = """
CREATE TABLE IF NOT EXISTS blobs (
    sha256 TEXT PRIMARY KEY NOT NULL,
    data BYTEA NOT NULL
);
CREATE TABLE IF NOT EXISTS documents (
    id TEXT PRIMARY KEY NOT NULL,
    original TEXT NOT NULL REFERENCES blobs(sha256),
    head BIGINT NOT NULL
);
-- Each successful revision is also the durable receipt for its write request.
CREATE TABLE IF NOT EXISTS revisions (
    seq BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    document TEXT NOT NULL REFERENCES documents(id) DEFERRABLE INITIALLY DEFERRED,
    name TEXT NOT NULL,
    sha256 TEXT NOT NULL REFERENCES blobs(sha256),
    request_id TEXT NOT NULL UNIQUE,
    fingerprint TEXT NOT NULL,
    UNIQUE (document, seq)
);
-- PostgreSQL requires both tables to exist before adding this circular reference.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conrelid = 'documents'::regclass AND conname = 'documents_head_revision'
    ) THEN
        ALTER TABLE documents ADD CONSTRAINT documents_head_revision
            FOREIGN KEY (id, head) REFERENCES revisions(document, seq);
    END IF;
END;
$$;
CREATE INDEX IF NOT EXISTS documents_by_head ON documents(head);
"""
_META = "r.document, r.id, r.name, r.sha256"
_UNAVAILABLE = "Document library is unavailable"
_CONNECT_TIMEOUT_SECONDS = 3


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
    _TRANSACTION_TIMEOUTS = "SET LOCAL statement_timeout = '5s'; SET LOCAL lock_timeout = '2s'"

    def __init__(self, dsn):
        if not isinstance(dsn, str) or not dsn.strip() or "\x00" in dsn:
            raise LibraryError(503, _UNAVAILABLE)
        self._dsn = dsn
        with self._transaction(write=True) as db:
            db.execute(_SCHEMA)

    @contextmanager
    def _transaction(self, *, write=False):
        try:
            with psycopg.connect(
                self._dsn, autocommit=True, connect_timeout=_CONNECT_TIMEOUT_SECONDS
            ) as db, db.transaction():
                db.execute(self._TRANSACTION_TIMEOUTS)
                # Receipt lookup must see any transaction that committed while
                # this one was waiting for the schema's lock.
                db.execute("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
                if write:
                    db.execute("SET LOCAL synchronous_commit = on")
                    # One write at a time per schema, including first saves
                    # with no document row to lock. Also serializes bootstrap.
                    db.execute(
                        """
                        SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(
                            'rocx.webapp_library:' || pg_catalog.current_schema(), 0
                        ))
                        """
                    )
                yield db
        except (psycopg.Error, OSError, UnicodeError):
            # Connection and SQL errors can include connection details or data.
            raise LibraryError(503, _UNAVAILABLE) from None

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

        with self._transaction(write=True) as db:
            receipt = self._receipt(db, request_id, fingerprint)
            if receipt is not None:
                return receipt

            head_seq = None
            if creating:
                document = uuid4().hex
                self._store_blob(db, original_digest, original)
            else:
                head_seq, stored_original = self._check_head(db, document, base)
                if original_digest is not None and original_digest != stored_original:
                    raise LibraryError(409, "Original data cannot be changed")

            self._store_blob(db, digest, data)
            seq, saved = self._append(db, document, name, digest, request_id, fingerprint)
            if creating:
                db.execute(
                    "INSERT INTO documents(id, original, head) VALUES (%s, %s, %s)",
                    (document, original_digest, seq),
                )
            else:
                self._advance(db, document, head_seq, seq)
            return saved

    @staticmethod
    def _receipt(db, request_id, fingerprint):
        row = db.execute(
            f"SELECT {_META}, r.fingerprint FROM revisions AS r WHERE r.request_id = %s",
            (request_id,),
        ).fetchone()
        if row is not None:
            if fingerprint != row[-1]:
                raise LibraryError(409, "requestId already used for a different write")
            return _meta(*row[:-1])
        return None

    @staticmethod
    def _check_head(db, document, base):
        head = db.execute(
            """
            SELECT d.head, d.original, r.id
            FROM documents AS d JOIN revisions AS r ON r.seq = d.head
            WHERE d.id = %s
            """,
            (document,),
        ).fetchone()
        if head is None:
            raise LibraryError(404, "Document not found")
        seq, original, revision = head
        if base != revision:
            raise LibraryError(409, "Stale base revision")
        return seq, original

    @staticmethod
    def _append(db, document, name, digest, request_id, fingerprint):
        revision = uuid4().hex
        (seq,) = db.execute(
            """
            INSERT INTO revisions(id, document, name, sha256, request_id, fingerprint)
            VALUES (%s, %s, %s, %s, %s, %s)
            RETURNING seq
            """,
            (revision, document, name, digest, request_id, fingerprint),
        ).fetchone()
        return seq, _meta(document, revision, name, digest)

    @staticmethod
    def _advance(db, document, previous, seq):
        updated = db.execute(
            "UPDATE documents SET head = %s WHERE id = %s AND head = %s",
            (seq, document, previous),
        )
        if updated.rowcount != 1:
            raise LibraryError(409, "Stale base revision")

    @staticmethod
    def _store_blob(db, digest, data):
        db.execute(
            "INSERT INTO blobs(sha256, data) VALUES (%s, %s) ON CONFLICT(sha256) DO NOTHING",
            (digest, data),
        )

    def recent(self):
        """List current metadata newest-save-first, without reading blob data."""
        with self._transaction() as db:
            rows = db.execute(
                f"""
                SELECT {_META} FROM documents AS d
                JOIN revisions AS r ON r.seq = d.head
                ORDER BY d.head DESC
                """
            )
            return {"documents": [_meta(*row) for row in rows]}

    def history(self, document):
        """List durable revisions newest-first; the first entry is the head."""
        _validate_id(document, "document")
        with self._transaction() as db:
            rows = db.execute(
                f"SELECT {_META} FROM revisions AS r WHERE r.document = %s ORDER BY r.seq DESC",
                (document,),
            )
            revisions = [_meta(*row) for row in rows]
            if not revisions:
                raise LibraryError(404, "Document not found")
            return {"revisions": revisions}

    def restore(self, *, document, base, revision, request_id):
        """Append a receipt pointing at a saved blob; exact retries replay it."""
        _validate_id(document, "document")
        _validate_id(base, "base revision")
        _validate_id(revision, "revision")
        _validate_id(request_id, "requestId")
        payload = json.dumps(["restore", document, base, revision], separators=(",", ":"))
        fingerprint = sha256(payload.encode("ascii")).hexdigest()

        with self._transaction(write=True) as db:
            receipt = self._receipt(db, request_id, fingerprint)
            if receipt is not None:
                return receipt
            head_seq, _ = self._check_head(db, document, base)
            source = db.execute(
                "SELECT name, sha256 FROM revisions WHERE document = %s AND id = %s",
                (document, revision),
            ).fetchone()
            if source is None:
                raise LibraryError(404, "Saved revision not found")
            name, digest = source
            seq, saved = self._append(db, document, name, digest, request_id, fingerprint)
            self._advance(db, document, head_seq, seq)
            return saved

    def load(self, document):
        _validate_id(document, "document")
        with self._transaction() as db:
            row = db.execute(
                f"""
                SELECT {_META}, original.data, current.data FROM documents AS d
                JOIN revisions AS r ON r.seq = d.head
                JOIN blobs AS original ON original.sha256 = d.original
                JOIN blobs AS current ON current.sha256 = r.sha256
                WHERE d.id = %s
                """,
                (document,),
            ).fetchone()
            if row is None:
                raise LibraryError(404, "Document not found")
            return _meta(*row[:4]), row[4], row[5]
