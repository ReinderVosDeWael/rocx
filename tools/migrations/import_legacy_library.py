"""One-time legacy library import; never imported by the editor."""

import argparse
from contextlib import closing, contextmanager
from hashlib import sha256
from itertools import zip_longest
import json
import os
from pathlib import Path
import re
import sqlite3


# Fixed to the legacy writer's contract, not future editor limits.
_MAX_BLOB = 2 * 1024 * 1024
_ID = re.compile(r"[A-Za-z0-9_-]{1,128}")
_SHA256 = re.compile(r"[a-f0-9]{64}")
_INVALID_NAME = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028\u2029\ud800-\udfff]")
_TABLES = ("blobs", "documents", "revisions")


class MigrationError(Exception):
    """An invalid source or destination."""


@contextmanager
def _legacy_database(path):
    try:
        path = Path(path).resolve(strict=True)
        if not path.is_file():
            raise MigrationError("Legacy library must be a regular file")
        # Immutable mode never writes journals or shared memory. It also never
        # performs recovery or detects concurrent writes: require offline input.
        if any(os.path.lexists(f"{path}{suffix}") for suffix in ("-journal", "-wal", "-shm")):
            raise MigrationError("Legacy library has journal sidecars; close it cleanly first")
        with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro&immutable=1", uri=True)) as db:
            db.execute("PRAGMA query_only = ON")
            db.execute("PRAGMA trusted_schema = OFF")
            db.execute("BEGIN")
            yield db
    except (OSError, sqlite3.Error, UnicodeError) as error:
        raise MigrationError("Cannot read a valid legacy library") from error


def _counts(db):
    return {table: db.execute(f"SELECT count(*) FROM {table}").fetchone()[0] for table in _TABLES}


def _matching(pattern, value):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def _validate_legacy(db):
    tables = {row[1] for row in db.execute("PRAGMA main.table_list") if row[2] == "table"}
    if not all(table in tables for table in _TABLES):
        raise MigrationError("Unrecognized legacy library schema")
    if db.execute("PRAGMA main.integrity_check").fetchone() != ("ok",):
        raise MigrationError("Legacy database failed its integrity check")

    # Check links explicitly: a head must belong to its document and be its
    # latest revision, neither of which was enforced by the legacy foreign key.
    if db.execute("""
        SELECT 1
        FROM documents AS d
        LEFT JOIN blobs AS b ON b.sha256 = d.original
        LEFT JOIN (
            SELECT document, max(seq) AS latest FROM revisions GROUP BY document
        ) AS r ON r.document = d.id
        WHERE b.sha256 IS NULL OR r.latest IS NULL OR d.head IS NOT r.latest
        UNION ALL
        SELECT 1
        FROM revisions AS r
        LEFT JOIN documents AS d ON d.id = r.document
        LEFT JOIN blobs AS b ON b.sha256 = r.sha256
        WHERE d.id IS NULL OR b.sha256 IS NULL
        LIMIT 1
    """).fetchone():
        raise MigrationError("Legacy library has invalid revision or blob references")
    if db.execute(
        "SELECT 1 FROM blobs WHERE typeof(data) != 'blob' OR length(data) NOT BETWEEN 1 AND ?",
        (_MAX_BLOB,),
    ).fetchone():
        raise MigrationError("Legacy library contains an invalid blob size or type")


def _blobs(db):
    for digest, data in db.execute("SELECT sha256, data FROM blobs ORDER BY sha256"):
        if not _matching(_SHA256, digest) or sha256(data).hexdigest() != digest:
            raise MigrationError("Legacy blob SHA-256 mismatch")
        yield digest, data


def _documents(db):
    for document, original, head in db.execute(
        "SELECT id, original, head FROM documents ORDER BY id"
    ):
        if not _matching(_ID, document) or not isinstance(head, int) or head < 1:
            raise MigrationError("Legacy document has an invalid ID or head")
        yield document, original, head


def _fingerprint(document, base, name, original, digest):
    payload = json.dumps([document, base, name, original, digest], separators=(",", ":"))
    return sha256(payload.encode("ascii")).hexdigest()


def _revisions(db):
    for seq, revision, document, name, digest, request_id, fingerprint, base, original in db.execute(
        """
        SELECT r.seq, r.id, r.document, r.name, r.sha256, r.request_id, r.fingerprint,
               lag(r.id) OVER (PARTITION BY r.document ORDER BY r.seq), d.original
        FROM revisions AS r JOIN documents AS d ON d.id = r.document
        ORDER BY r.seq
        """
    ):
        if (
            not isinstance(seq, int)
            or seq < 1
            or not _matching(_ID, revision)
            or not _matching(_ID, request_id)
            or not isinstance(name, str)
            or not name.strip()
            or _INVALID_NAME.search(name)
            or len(name.encode("utf-8")) > 255
        ):
            raise MigrationError("Legacy revision has invalid metadata")
        # Update retries may originally have omitted or repeated the original.
        possible_originals = (original,) if base is None else (None, original)
        if not any(
            fingerprint == _fingerprint(document if base else None, base, name, old, digest)
            for old in possible_originals
        ):
            raise MigrationError("Legacy revision has an invalid save receipt fingerprint")
        yield seq, revision, document, name, digest, request_id, fingerprint


# This order matches Library.save(): revisions defer their document reference;
# documents must see their actual head revision at insertion time.
_COPY = (
    (
        "INSERT INTO blobs(sha256, data) VALUES (%s, %s)",
        'SELECT sha256, data FROM blobs ORDER BY sha256 COLLATE "C"',
        _blobs,
    ),
    (
        """
        INSERT INTO revisions(seq, id, document, name, sha256, request_id, fingerprint)
        OVERRIDING SYSTEM VALUE VALUES (%s, %s, %s, %s, %s, %s, %s)
        """,
        "SELECT seq, id, document, name, sha256, request_id, fingerprint FROM revisions ORDER BY seq",
        _revisions,
    ),
    (
        "INSERT INTO documents(id, original, head) VALUES (%s, %s, %s)",
        'SELECT id, original, head FROM documents ORDER BY id COLLATE "C"',
        _documents,
    ),
)


def _validate_destination(db):
    # Library does not store a schema version. Check the features this import
    # needs before loading any data, not just whether the table names exist.
    if db.execute("""
        SELECT attidentity = 'a' AND atttypid = 'pg_catalog.int8'::regtype
        FROM pg_catalog.pg_attribute
        WHERE attrelid = 'revisions'::regclass AND attname = 'seq' AND NOT attisdropped
    """).fetchone() != (True,):
        raise MigrationError("Destination does not have the current library identity")

    links = db.execute("""
        SELECT conrelid::regclass::text, confrelid::regclass::text,
               ARRAY(SELECT a.attname::text
                     FROM unnest(conkey) WITH ORDINALITY AS k(num, pos)
                     JOIN pg_catalog.pg_attribute AS a
                       ON a.attrelid = conrelid AND a.attnum = k.num
                     ORDER BY k.pos),
               ARRAY(SELECT a.attname::text
                     FROM unnest(confkey) WITH ORDINALITY AS k(num, pos)
                     JOIN pg_catalog.pg_attribute AS a
                       ON a.attrelid = confrelid AND a.attnum = k.num
                     ORDER BY k.pos),
               condeferred
        FROM pg_catalog.pg_constraint
        WHERE contype = 'f' AND convalidated
          AND conrelid IN ('documents'::regclass, 'revisions'::regclass)
    """)
    actual = {
        (table, parent, tuple(keys), tuple(parent_keys), deferred)
        for table, parent, keys, parent_keys, deferred in links
    }
    expected = {
        ("documents", "blobs", ("original",), ("sha256",), False),
        ("documents", "revisions", ("id", "head"), ("document", "seq"), False),
        ("revisions", "blobs", ("sha256",), ("sha256",), False),
        ("revisions", "documents", ("document",), ("id",), True),
    }
    if not expected <= actual:
        raise MigrationError("Destination does not have the current library foreign keys")


def import_legacy_library(source, dsn):
    """Import once into initialized, empty Library tables; return committed counts."""
    import psycopg
    from psycopg import sql

    if not dsn:
        raise MigrationError("Set ROCX_DATABASE_URL to an initialized, empty PostgreSQL library")
    try:
        with _legacy_database(source) as legacy:
            _validate_legacy(legacy)
            counts = _counts(legacy)
            with psycopg.connect(dsn) as db:
                db.execute("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
                db.execute("SET LOCAL synchronous_commit = on")
                # Match Library's writer/bootstrap lock, then lock its tables
                # against other writers before testing that they are empty.
                schema, = db.execute("SELECT pg_catalog.current_schema()").fetchone()
                if schema is None:
                    raise MigrationError("Destination must have an initialized library schema")
                db.execute(sql.SQL("SET LOCAL search_path TO {}").format(sql.Identifier(schema)))
                db.execute("""
                    SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(
                        'rocx.webapp_library:' || pg_catalog.current_schema(), 0
                    ))
                """)
                db.execute("LOCK TABLE blobs, documents, revisions IN SHARE ROW EXCLUSIVE MODE")
                _validate_destination(db)
                if any(_counts(db).values()):
                    raise MigrationError("Destination library is not empty")

                for insert, _, rows in _COPY:
                    for row in rows(legacy):
                        db.execute(insert, row)
                db.execute("SET CONSTRAINTS ALL IMMEDIATE")
                if _counts(db) != counts:
                    raise MigrationError("Destination row counts differ from the source")
                for _, select, rows in _COPY:
                    # Read back the actual staged rows (including every byte),
                    # in bounded batches rather than loading the whole library.
                    with db.cursor("verify_import") as readback:
                        readback.itersize = 8
                        readback.execute(select)
                        if any(left != right for left, right in zip_longest(rows(legacy), readback)):
                            raise MigrationError("Destination rows differ from the source")

                if counts["revisions"]:
                    last, = db.execute("SELECT max(seq) FROM revisions").fetchone()
                    if last == 2**63 - 1:
                        raise MigrationError("Legacy revision sequence is exhausted")
                    # Unlike setval(), RESTART is rolled back with the import.
                    db.execute(
                        sql.SQL("ALTER TABLE revisions ALTER COLUMN seq RESTART WITH {}").format(
                            sql.Literal(last + 1)
                        )
                    )
            return counts
    except psycopg.Error:
        # Driver errors can include DSN details or user document metadata.
        raise MigrationError(
            "PostgreSQL import failed; check the target connection and schema"
        ) from None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Offline legacy library database file")
    args = parser.parse_args()
    try:
        if not os.environ.get("ROCX_DATABASE_URL"):
            raise MigrationError("Set ROCX_DATABASE_URL to an initialized, empty PostgreSQL library")
        counts = import_legacy_library(args.source, os.environ["ROCX_DATABASE_URL"])
    except ImportError:
        parser.exit(1, "Import requires the editor's PostgreSQL dependency (psycopg).\n")
    except MigrationError as error:
        parser.exit(1, f"Import refused: {error}\n")
    print("Imported " + ", ".join(f"{count} {table}" for table, count in counts.items()) + ".")


if __name__ == "__main__":
    main()
