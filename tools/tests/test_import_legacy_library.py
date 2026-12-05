from contextlib import closing
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

from tools.migrations.import_legacy_library import MigrationError, import_legacy_library
from tools.pg_test_library import temporary_library


# Storage layout from the legacy writer, independent of the importer.
_SCHEMA = """
CREATE TABLE blobs (
    sha256 TEXT PRIMARY KEY NOT NULL, data BLOB NOT NULL
);
CREATE TABLE documents (
    id TEXT PRIMARY KEY NOT NULL, original TEXT NOT NULL REFERENCES blobs(sha256),
    head INTEGER NOT NULL REFERENCES revisions(seq)
);
CREATE TABLE revisions (
    seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE,
    document TEXT NOT NULL REFERENCES documents(id) DEFERRABLE INITIALLY DEFERRED,
    name TEXT NOT NULL, sha256 TEXT NOT NULL REFERENCES blobs(sha256),
    request_id TEXT NOT NULL UNIQUE, fingerprint TEXT NOT NULL
);
CREATE INDEX documents_by_head ON documents(head);
"""


def _docx(text):
    from docx import Document

    output = BytesIO()
    document = Document()
    document.sections[0].header.paragraphs[0].text = "Preserved header"
    document.add_paragraph(text)
    document.save(output)
    return output.getvalue()


def _fixture(path):
    original, first, edited = (_docx(text) for text in ("Original", "First", "Edited"))
    requests = [
        dict(document=None, base=None, name="Initial.docx", request_id="create_a",
             original=original, data=first),
        dict(document=None, base=None, name="Other.docx", request_id="create_b",
             original=first, data=first),
        dict(document="a", base="rev_a", name="Édit 📄.docx", request_id="edit_a",
             original=original, data=edited),
        dict(document="a", base="rev_edit", name="Latest.docx", request_id="latest_a",
             original=None, data=edited),
    ]
    with closing(sqlite3.connect(path)) as db:
        db.execute("PRAGMA foreign_keys = ON")
        db.executescript(_SCHEMA)
        receipts = []
        with db:
            for seq, document, revision, request in zip(
                (2, 4, 7, 11), ("a", "b", "a", "a"),
                ("rev_a", "rev_b", "rev_edit", "rev_latest"), requests, strict=True,
            ):
                for data in (request["original"], request["data"]):
                    if data is not None:
                        db.execute("INSERT OR IGNORE INTO blobs VALUES (?, ?)",
                                   (sha256(data).hexdigest(), data))
                digest = sha256(request["data"]).hexdigest()
                original_digest = (
                    sha256(request["original"]).hexdigest() if request["original"] else None
                )
                payload = [
                    request["document"], request["base"], request["name"], original_digest, digest,
                ]
                fingerprint = sha256(json.dumps(payload, separators=(",", ":")).encode()).hexdigest()
                db.execute("INSERT INTO revisions VALUES (?, ?, ?, ?, ?, ?, ?)",
                           (seq, revision, document, request["name"], digest,
                            request["request_id"], fingerprint))
                if request["document"] is None:
                    db.execute("INSERT INTO documents VALUES (?, ?, ?)", (document, original_digest, seq))
                else:
                    db.execute("UPDATE documents SET head = ? WHERE id = ?", (seq, document))
                receipts.append(dict(document=document, revision=revision, name=request["name"],
                                     sha256=digest))
    return requests, receipts


class ImportLegacyLibraryTests(unittest.TestCase):
    def setUp(self):
        self.dsn = self.enterContext(temporary_library())

        from tools.webapp_library import Library

        self.library = Library(self.dsn)
        root = Path(self.enterContext(TemporaryDirectory()))
        self.source = root / "library #1?legacy.sqlite3"
        self.requests, self.receipts = _fixture(self.source)

    def _snapshot(self, connect, path_or_dsn):
        with closing(connect(path_or_dsn)) as db:
            return [
                db.execute(query).fetchall()
                for query in (
                    "SELECT sha256, data FROM blobs ORDER BY sha256",
                    "SELECT id, original, head FROM documents ORDER BY id",
                    "SELECT seq, id, document, name, sha256, request_id, fingerprint "
                    "FROM revisions ORDER BY seq",
                )
            ]

    def _destination(self):
        import psycopg

        return self._snapshot(psycopg.connect, self.dsn)

    def _mutate_source(self, query, params=()):
        with closing(sqlite3.connect(self.source)) as db, db:
            db.execute(query, params)

    def test_preserves_every_row_and_exact_save_retries_without_touching_source(self):
        from tools.webapp_library import Library

        stat = self.source.stat()
        source_bytes = self.source.read_bytes()
        expected = self._snapshot(sqlite3.connect, self.source)
        self.assertEqual(
            import_legacy_library(self.source, self.dsn),
            {"blobs": 3, "documents": 2, "revisions": 4},
        )
        self.assertEqual(self._destination(), expected)
        self.assertEqual(self.source.read_bytes(), source_bytes)
        self.assertEqual(self.source.stat().st_mtime_ns, stat.st_mtime_ns)
        self.assertEqual(self.source.stat().st_ctime_ns, stat.st_ctime_ns)
        self.assertEqual(list(self.source.parent.iterdir()), [self.source])

        reopened = Library(self.dsn)
        recent = {"documents": [self.receipts[3], self.receipts[1]]}
        self.assertEqual(reopened.recent(), recent)
        self.assertEqual(
            reopened.load("a"),
            (self.receipts[3], self.requests[0]["original"], self.requests[3]["data"]),
        )
        for request, receipt in zip(self.requests, self.receipts, strict=True):
            self.assertEqual(reopened.save(**request), receipt)
        self.assertEqual(reopened.recent(), recent)
        self.assertEqual(self._destination(), expected)

        saved = reopened.save(**(self.requests[1] | {
            "document": "b", "base": "rev_b", "request_id": "new_b", "original": None,
        }))
        self.assertEqual(reopened.recent(), {"documents": [saved, self.receipts[3]]})
        self.assertEqual(self._destination()[2][-1][0], 12)

    def test_cli_reports_success_and_refuses_to_repeat(self):
        command = [
            sys.executable, "-B", "-m", "tools.migrations.import_legacy_library", str(self.source),
        ]
        env = os.environ | {"ROCX_DATABASE_URL": self.dsn}
        result = subprocess.run(command, env=env, capture_output=True, text=True, timeout=20)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "Imported 3 blobs, 2 documents, 4 revisions.\n")

        before = self._destination()
        retry = subprocess.run(command, env=env, capture_output=True, text=True, timeout=20)
        self.assertEqual(retry.returncode, 1)
        self.assertIn("Destination library is not empty", retry.stderr)
        self.assertEqual(self._destination(), before)

    def test_nonempty_destination_is_unchanged(self):
        import psycopg

        # Even a destination with just one blob is not empty.
        data = b"pre-existing blob"
        with psycopg.connect(self.dsn) as db:
            db.execute("INSERT INTO blobs VALUES (%s, %s)", (sha256(data).hexdigest(), data))
        before = self._destination()
        with self.assertRaisesRegex(MigrationError, "not empty"):
            import_legacy_library(self.source, self.dsn)
        self.assertEqual(self._destination(), before)

    def test_invalid_sources_leave_destination_empty(self):
        digest = sha256(self.requests[0]["original"]).hexdigest()
        before = self.source.read_bytes()
        for query, params, message in (
            ("UPDATE blobs SET data = zeroblob(length(data)) WHERE sha256 = ?", (digest,), "SHA-256"),
            ("UPDATE blobs SET data = zeroblob(2097153) WHERE sha256 = ?", (digest,), "blob size"),
            ("DELETE FROM blobs WHERE sha256 = ?", (digest,), "references"),
            ("UPDATE documents SET head = 4 WHERE id = 'a'", (), "references"),
            ("UPDATE documents SET head = 7 WHERE id = 'a'", (), "references"),
            ("UPDATE revisions SET fingerprint = ? WHERE seq = 11", ("0" * 64,), "fingerprint"),
        ):
            with self.subTest(message=message, query=query):
                self.source.write_bytes(before)
                self._mutate_source(query, params)
                invalid = self.source.read_bytes()
                with self.assertRaisesRegex(MigrationError, message):
                    import_legacy_library(self.source, self.dsn)
                self.assertEqual(self.source.read_bytes(), invalid)
                self.assertEqual(self._destination(), [[], [], []])

    def test_journal_sidecars_are_never_touched(self):
        sidecar = self.source.with_name(self.source.name + "-journal")
        sidecar.write_bytes(b"journal")
        with self.assertRaisesRegex(MigrationError, "journal sidecars"):
            import_legacy_library(self.source, self.dsn)
        self.assertEqual(sidecar.read_bytes(), b"journal")
        self.assertEqual(self._destination(), [[], [], []])

    def test_destination_failure_rolls_back_then_retry_imports(self):
        import psycopg

        with psycopg.connect(self.dsn) as db:
            db.execute("ALTER TABLE documents ADD CONSTRAINT reject_a CHECK (id <> 'a')")
        with self.assertRaisesRegex(MigrationError, "PostgreSQL import failed"):
            import_legacy_library(self.source, self.dsn)
        self.assertEqual(self._destination(), [[], [], []])
        with psycopg.connect(self.dsn) as db:
            db.execute("ALTER TABLE documents DROP CONSTRAINT reject_a")
        self.assertEqual(import_legacy_library(self.source, self.dsn)["revisions"], 4)

    def test_incompatible_destination_is_refused_before_copying(self):
        import psycopg

        with psycopg.connect(self.dsn) as db:
            db.execute("ALTER TABLE documents DROP CONSTRAINT documents_head_revision")
        with self.assertRaisesRegex(MigrationError, "current library foreign keys"):
            import_legacy_library(self.source, self.dsn)
        self.assertEqual(self._destination(), [[], [], []])


if __name__ == "__main__":
    unittest.main()
