use std::sync::Barrier;

use super::*;

const UPLOADED: &[u8] = include_bytes!("../../rocx-core/tests/fixtures/imported-editor.docx");
const SAVED: &[u8] = include_bytes!("../../rocx-core/tests/fixtures/imported-entry-stories.docx");
const EDITED: &[u8] = include_bytes!("../../rocx-core/tests/fixtures/imported-table-cells.docx");

struct Database {
    admin: Connection,
    schema: String,
    dsn: String,
}

impl Database {
    fn scoped() -> Self {
        let dsn = std::env::var("ROCX_TEST_DATABASE_URL")
            .expect("Set ROCX_TEST_DATABASE_URL to a dedicated PostgreSQL 19 test database");
        let mut admin = Connection::open(&dsn).expect("connect to dedicated test database");
        let result = admin
            .query("SELECT current_setting('server_version_num')::bigint", &[])
            .unwrap();
        let version = result.rows().next().unwrap().int(0).unwrap();
        assert_eq!(version / 10_000, 19, "qualification requires PostgreSQL 19");
        let schema = format!("rocx_rust_test_{}", identifier());
        let scoped_dsn = if dsn.starts_with("postgres://") || dsn.starts_with("postgresql://") {
            let separator = if dsn.contains('?') { '&' } else { '?' };
            format!("{dsn}{separator}options=-csearch_path%3D{schema}")
        } else {
            format!("{dsn} options='-csearch_path={schema}'")
        };
        admin
            .batch("SET statement_timeout = '5s'; SET lock_timeout = '5s'")
            .unwrap();
        admin.batch(&format!("CREATE SCHEMA {schema}")).unwrap();
        Self {
            admin,
            schema,
            dsn: scoped_dsn,
        }
    }

    fn connection(&self) -> Connection {
        let mut db = Connection::open(&self.dsn).unwrap();
        let schema = db.query("SELECT current_schema()::text", &[]).unwrap();
        assert_eq!(schema.rows().next().unwrap().text(0).unwrap(), self.schema);
        db
    }

    fn library(&self) -> Library {
        self.connection();
        Library::new(&self.dsn).unwrap()
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        if self
            .admin
            .batch(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .is_err()
        {
            eprintln!("Could not remove isolated test schema {}", self.schema);
            assert!(std::thread::panicking());
        }
    }
}

fn new_save() -> Save<'static> {
    Save {
        document: None,
        base: None,
        name: "Initial 📄.docx",
        request_id: "create",
        original: Some(UPLOADED),
        data: SAVED,
    }
}

fn next_save(first: &Metadata) -> Save<'_> {
    Save {
        document: Some(&first.document),
        base: Some(&first.revision),
        name: "Edited.docx",
        request_id: "edit",
        original: None,
        data: EDITED,
    }
}

fn message<T: std::fmt::Debug>(result: Result<T, LibraryError>, status: u16, message: &str) {
    let error = result.unwrap_err();
    assert_eq!((error.status, error.message.as_str()), (status, message));
}

#[test]
fn invalid_inputs_fail_before_connecting() {
    let library = Library { dsn: String::new() };
    for name in [
        "",
        " \u{a0}",
        "bad\u{7f}.docx",
        "bad\u{2028}.docx",
        &"é".repeat(128),
    ] {
        message(
            library.save(Save { name, ..new_save() }),
            400,
            "Invalid document name",
        );
    }
    message(
        library.save(Save {
            request_id: "a b",
            ..new_save()
        }),
        400,
        "Invalid requestId",
    );
    message(
        library.save(Save {
            base: Some("x"),
            ..new_save()
        }),
        400,
        "A new document cannot have a base revision",
    );
    message(
        library.save(Save {
            document: Some("document"),
            ..new_save()
        }),
        400,
        "Invalid base revision",
    );
    message(
        library.save(Save {
            original: None,
            ..new_save()
        }),
        400,
        "Original data must be nonempty bytes",
    );
    message(
        library.save(Save {
            data: &[],
            ..new_save()
        }),
        400,
        "Document data must be nonempty bytes",
    );
    message(
        library.save(Save {
            data: &vec![0; MAX_DOCX + 1],
            ..new_save()
        }),
        413,
        "Document data exceeds the 2097152-byte limit",
    );
    message(library.load("坏"), 400, "Invalid document");
    message(library.restore("a", "b", "?", "c"), 400, "Invalid revision");
    let error = Library::new("invalid_parameter=secret").err().unwrap();
    assert_eq!(
        (error.status, error.message.as_str()),
        (503, "Document library is unavailable")
    );
}

#[test]
#[ignore = "requires a dedicated PostgreSQL 19 database"]
fn save_reopen_restore_and_retry_exact_bytes() {
    let database = Database::scoped();
    let library = database.library();
    assert!(library.recent().unwrap().is_empty());
    message(library.load("missing"), 404, "Document not found");
    message(library.history("missing"), 404, "Document not found");
    let first = library.save(new_save()).unwrap();
    assert_eq!(library.save(new_save()).unwrap(), first);
    message(
        library.save(Save {
            name: "Different.docx",
            ..new_save()
        }),
        409,
        "requestId already used for a different write",
    );
    message(
        library.save(Save {
            original: Some(EDITED),
            ..next_save(&first)
        }),
        409,
        "Original data cannot be changed",
    );
    let second = library.save(next_save(&first)).unwrap();
    message(
        library.save(Save {
            request_id: "retryable",
            ..next_save(&first)
        }),
        409,
        "Stale base revision",
    );
    drop(library);

    let library = database.library();
    assert_eq!(
        library.load(&first.document).unwrap(),
        (second.clone(), UPLOADED.into(), EDITED.into())
    );
    message(
        library.restore(
            &first.document,
            &first.revision,
            &first.revision,
            "retryable",
        ),
        409,
        "Stale base revision",
    );
    message(
        library.restore(&first.document, &second.revision, "missing", "retryable"),
        404,
        "Saved revision not found",
    );
    message(
        library.restore(&first.document, &second.revision, &first.revision, "edit"),
        409,
        "requestId already used for a different write",
    );
    let restored = library
        .restore(
            &first.document,
            &second.revision,
            &first.revision,
            "retryable",
        )
        .unwrap();
    assert_ne!(restored.revision, first.revision);
    assert_eq!(restored.document, first.document);
    assert_eq!(restored.name, first.name);
    assert_eq!(restored.sha256, first.sha256);
    drop(library);
    let library = database.library();
    assert_eq!(library.recent().unwrap(), vec![restored.clone()]);
    assert_eq!(
        library.load(&first.document).unwrap(),
        (restored.clone(), UPLOADED.into(), SAVED.into())
    );
    assert_eq!(
        library
            .restore(
                &first.document,
                &second.revision,
                &first.revision,
                "retryable"
            )
            .unwrap(),
        restored
    );
    assert_eq!(library.save(next_save(&first)).unwrap(), second);
    assert_eq!(
        library.history(&first.document).unwrap(),
        vec![restored, second, first]
    );
}

#[test]
#[ignore = "requires a dedicated PostgreSQL 19 database"]
fn concurrent_bootstrap_create_save_and_restore_serialize() {
    let database = Database::scoped();
    let dsn = &database.dsn;
    let barrier = Barrier::new(2);
    let first = std::thread::scope(|scope| {
        let create = || {
            barrier.wait();
            Library::new(dsn).unwrap().save(new_save()).unwrap()
        };
        let a = scope.spawn(create);
        let b = create();
        assert_eq!(a.join().unwrap(), b);
        b
    });

    let library = database.library();
    let second = library.save(next_save(&first)).unwrap();
    let winner = std::thread::scope(|scope| {
        let save = scope.spawn(|| {
            barrier.wait();
            library.save(Save {
                request_id: "racing_save",
                ..next_save(&second)
            })
        });
        barrier.wait();
        let restore = library.restore(
            &first.document,
            &second.revision,
            &first.revision,
            "racing_restore",
        );
        match (save.join().unwrap(), restore) {
            (Ok(saved), Err(error)) | (Err(error), Ok(saved)) => {
                assert_eq!(error, stale());
                saved
            }
            other => panic!("expected one winner and one stale write, got {other:?}"),
        }
    });
    assert_eq!(
        library.history(&first.document).unwrap(),
        vec![winner, second, first]
    );
}

#[test]
#[ignore = "requires a dedicated PostgreSQL 19 database"]
fn lock_failure_is_bounded_redacted_and_leaves_no_receipt() {
    let database = Database::scoped();
    let library = database.library();
    let mut blocker = database.connection();
    blocker.batch("BEGIN").unwrap();
    blocker.batch(WRITER_LOCK).unwrap();
    let start = std::time::Instant::now();
    message(
        library.save(new_save()),
        503,
        "Document library is unavailable",
    );
    assert!(start.elapsed() < std::time::Duration::from_secs(6));
    assert!(library.recent().unwrap().is_empty());
    blocker.batch("ROLLBACK").unwrap();
    let saved = library.save(new_save()).unwrap();
    assert_eq!(library.history(&saved.document).unwrap(), vec![saved]);
}

#[test]
fn deployed_fingerprints_match_python_json() {
    let digest = sha256(b"Legacy edited\0");
    let original = sha256(b"Legacy original\0");
    assert_eq!(
        fingerprint(&[
            Some("a"),
            Some("rev_a"),
            Some("Édit 📄 \"\\.docx"),
            Some(&original),
            Some(&digest)
        ]),
        "a91976ce35f1b8aea5918c089b86ca7672904343046f2060c7e5b8c05ef7ee92"
    );
    assert_eq!(
        fingerprint(&[
            Some("restore"),
            Some("a"),
            Some("rev_latest"),
            Some("rev_a")
        ]),
        "2355a7660f45201d2204f95491f41c20fe25d3ead7e2d5926af6f0f748c40534"
    );
}

#[test]
#[ignore = "requires a dedicated PostgreSQL 19 database"]
fn opens_deployed_postgres_schema_and_replays_existing_receipts() {
    let database = Database::scoped();
    let mut db = database.connection();
    // Layout and receipt fingerprints from the former Python writer. Seed
    // without invoking the Rust schema bootstrap or receipt writer.
    db.batch(
        "CREATE TABLE blobs (sha256 TEXT PRIMARY KEY NOT NULL, data BYTEA NOT NULL);
         CREATE TABLE documents (
             id TEXT PRIMARY KEY NOT NULL, original TEXT NOT NULL REFERENCES blobs(sha256),
             head BIGINT NOT NULL
         );
         CREATE TABLE revisions (
             seq BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY, id TEXT NOT NULL UNIQUE,
             document TEXT NOT NULL REFERENCES documents(id) DEFERRABLE INITIALLY DEFERRED,
             name TEXT NOT NULL, sha256 TEXT NOT NULL REFERENCES blobs(sha256),
             request_id TEXT NOT NULL UNIQUE, fingerprint TEXT NOT NULL, UNIQUE (document, seq)
         );
         ALTER TABLE documents ADD CONSTRAINT documents_head_revision
             FOREIGN KEY (id, head) REFERENCES revisions(document, seq);
         CREATE INDEX documents_by_head ON documents(head);",
    )
    .unwrap();
    let original = b"Legacy original\0";
    let first = b"Legacy first\0";
    let edited = b"Legacy edited\0";
    db.batch("BEGIN").unwrap();
    for bytes in [original.as_slice(), first, edited] {
        db.query(
            "INSERT INTO blobs VALUES ($1, $2)",
            &[(&sha256(bytes)).into(), Param::Bytes(bytes)],
        )
        .unwrap();
    }
    for (revision, name, digest, request, fingerprint) in [
        (
            "rev_a",
            "Initial.docx",
            sha256(first),
            "create_a",
            "d4721fa0dd1a1a5c76922f27dc93b4efbb7c032318624f00009d76fdf1d3bbdd",
        ),
        (
            "rev_edit",
            "Édit 📄 \"\\.docx",
            sha256(edited),
            "edit_a",
            "a91976ce35f1b8aea5918c089b86ca7672904343046f2060c7e5b8c05ef7ee92",
        ),
        (
            "rev_latest",
            "Latest.docx",
            sha256(edited),
            "latest_a",
            "fc1baa6626a2d3101622cbb6fb12cf81cd432c477a75db5e09d8d832dbbeaf5a",
        ),
        (
            "rev_restored",
            "Initial.docx",
            sha256(first),
            "restore_a",
            "2355a7660f45201d2204f95491f41c20fe25d3ead7e2d5926af6f0f748c40534",
        ),
    ] {
        db.query(
            "INSERT INTO revisions (id, document, name, sha256, request_id, fingerprint)
             VALUES ($1, 'a', $2, $3, $4, $5)",
            &[
                revision.into(),
                name.into(),
                (&digest).into(),
                request.into(),
                fingerprint.into(),
            ],
        )
        .unwrap();
    }
    db.query(
        "INSERT INTO documents VALUES ('a', $1, 4)",
        &[(&sha256(original)).into()],
    )
    .unwrap();
    db.batch("COMMIT").unwrap();
    let library = database.library();
    let history = library.history("a").unwrap();
    let restored = library
        .restore("a", "rev_latest", "rev_a", "restore_a")
        .unwrap();
    assert_eq!(restored, history[0]);
    assert_eq!(restored.revision, "rev_restored");
    assert_eq!(
        library.load("a").unwrap(),
        (restored, original.to_vec(), first.to_vec())
    );
    let edit = library
        .save(Save {
            document: Some("a"),
            base: Some("rev_a"),
            name: "Édit 📄 \"\\.docx",
            request_id: "edit_a",
            original: Some(original),
            data: edited,
        })
        .unwrap();
    assert_eq!(edit, history[2]);
    assert_eq!(library.history("a").unwrap(), history);
}

#[cfg(feature = "legacy-import")]
mod legacy {
    use super::*;
    use crate::migration::{Counts, import_legacy_library};
    use rusqlite::{Connection as Sqlite, params};
    use std::path::PathBuf;

    const ORIGINAL: &[u8] = b"Legacy original\0";
    const FIRST: &[u8] = b"Legacy first\0";
    const LATEST: &[u8] = b"Legacy edited\0";
    const EDIT_NAME: &str = "Édit 📄 \"\\.docx";
    const SQLITE_SCHEMA: &str = "
        CREATE TABLE blobs (sha256 TEXT PRIMARY KEY NOT NULL, data BLOB NOT NULL);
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
        CREATE INDEX documents_by_head ON documents(head);";

    struct Fixture {
        _root: tempfile::TempDir,
        file: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let file = root.path().join("library #1?legacy ☃.sqlite3");
            let db = Sqlite::open(&file).unwrap();
            db.execute_batch(SQLITE_SCHEMA).unwrap();
            db.execute_batch("BEGIN").unwrap();
            for bytes in [ORIGINAL, FIRST, LATEST] {
                db.execute(
                    "INSERT INTO blobs VALUES (?, ?)",
                    params![sha256(bytes), bytes],
                )
                .unwrap();
            }
            // These fingerprints were independently computed using the old Python writer's
            // compact JSON serialization. Do not compute them from the migration code.
            for (seq, id, name, bytes, request, receipt) in [
                (
                    2,
                    "rev_a",
                    "Initial.docx",
                    FIRST,
                    "create_a",
                    "d4721fa0dd1a1a5c76922f27dc93b4efbb7c032318624f00009d76fdf1d3bbdd",
                ),
                (
                    7,
                    "rev_edit",
                    EDIT_NAME,
                    LATEST,
                    "edit_a",
                    "a91976ce35f1b8aea5918c089b86ca7672904343046f2060c7e5b8c05ef7ee92",
                ),
                (
                    11,
                    "rev_latest",
                    "Latest.docx",
                    LATEST,
                    "latest_a",
                    "fc1baa6626a2d3101622cbb6fb12cf81cd432c477a75db5e09d8d832dbbeaf5a",
                ),
            ] {
                db.execute(
                    "INSERT INTO revisions VALUES (?, ?, 'a', ?, ?, ?, ?)",
                    params![seq, id, name, sha256(bytes), request, receipt],
                )
                .unwrap();
            }
            db.execute(
                "INSERT INTO documents VALUES ('a', ?, 11)",
                [sha256(ORIGINAL)],
            )
            .unwrap();
            db.execute_batch("COMMIT").unwrap();
            Self { _root: root, file }
        }

        fn mutate(&self, sql: &str) {
            let db = Sqlite::open(&self.file).unwrap();
            db.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
            db.execute_batch(sql).unwrap();
        }
    }

    #[test]
    #[ignore = "requires a dedicated PostgreSQL 19 database"]
    fn imports_exact_rows_replays_legacy_receipts_and_restarts_identity() {
        let database = Database::scoped();
        let library = database.library();
        let source = Fixture::new();
        let bytes = std::fs::read(&source.file).unwrap();
        let modified = source.file.metadata().unwrap().modified().unwrap();
        assert_eq!(
            import_legacy_library(&source.file, &database.dsn).unwrap(),
            Counts {
                blobs: 3,
                documents: 1,
                revisions: 3
            },
        );
        assert_eq!(std::fs::read(&source.file).unwrap(), bytes);
        assert_eq!(
            source.file.metadata().unwrap().modified().unwrap(),
            modified
        );
        assert_eq!(source.file.parent().unwrap().read_dir().unwrap().count(), 1);

        let history = library.history("a").unwrap();
        assert_eq!(
            history
                .iter()
                .map(|row| row.revision.as_str())
                .collect::<Vec<_>>(),
            ["rev_latest", "rev_edit", "rev_a"]
        );
        assert_eq!(
            library.load("a").unwrap(),
            (history[0].clone(), ORIGINAL.into(), LATEST.into())
        );
        let requests = [
            Save {
                document: Some("a"),
                base: Some("rev_edit"),
                name: "Latest.docx",
                request_id: "latest_a",
                original: None,
                data: LATEST,
            },
            Save {
                document: Some("a"),
                base: Some("rev_a"),
                name: EDIT_NAME,
                request_id: "edit_a",
                original: Some(ORIGINAL),
                data: LATEST,
            },
            Save {
                document: None,
                base: None,
                name: "Initial.docx",
                request_id: "create_a",
                original: Some(ORIGINAL),
                data: FIRST,
            },
        ];
        for (request, receipt) in requests.into_iter().zip(history.iter()) {
            assert_eq!(library.save(request).unwrap(), *receipt);
        }
        assert_eq!(library.history("a").unwrap(), history);
        let restored = library
            .restore("a", "rev_latest", "rev_a", "post_import")
            .unwrap();
        assert_eq!(
            library.load("a").unwrap(),
            (restored, ORIGINAL.into(), FIRST.into())
        );
        let mut db = database.connection();
        let max = db.query("SELECT max(seq) FROM revisions", &[]).unwrap();
        assert_eq!(max.rows().next().unwrap().int(0).unwrap(), 12);
        assert_eq!(
            import_legacy_library(&source.file, &database.dsn)
                .unwrap_err()
                .to_string(),
            "Destination library is not empty"
        );
    }

    #[test]
    #[ignore = "requires a dedicated PostgreSQL 19 database"]
    fn corrupt_sources_sidecars_and_unready_targets_are_refused_atomically() {
        let database = Database::scoped();
        let library = database.library();
        for (mutation, message) in [
            (
                "UPDATE blobs SET data = zeroblob(length(data))",
                "SHA-256 mismatch",
            ),
            (
                "UPDATE blobs SET data = zeroblob(2097153)",
                "invalid blob size",
            ),
            ("DELETE FROM blobs", "invalid revision or blob references"),
            (
                "UPDATE documents SET head = 7",
                "invalid revision or blob references",
            ),
            (
                "UPDATE revisions SET fingerprint = 'bad' WHERE seq = 11",
                "invalid save receipt fingerprint",
            ),
            (
                "UPDATE revisions SET seq = 9223372036854775807 WHERE seq = 11;
              UPDATE documents SET head = 9223372036854775807",
                "sequence is exhausted",
            ),
        ] {
            let source = Fixture::new();
            source.mutate(mutation);
            let before = std::fs::read(&source.file).unwrap();
            let result = import_legacy_library(&source.file, &database.dsn).unwrap_err();
            assert!(result.to_string().contains(message), "{result}");
            assert!(library.recent().unwrap().is_empty());
            assert_eq!(std::fs::read(&source.file).unwrap(), before);
        }
        let source = Fixture::new();
        let sidecar = source
            .file
            .with_file_name("library #1?legacy ☃.sqlite3-wal");
        std::fs::write(&sidecar, b"existing WAL").unwrap();
        assert!(
            import_legacy_library(&source.file, &database.dsn)
                .unwrap_err()
                .to_string()
                .contains("journal sidecars")
        );
        assert_eq!(std::fs::read(&sidecar).unwrap(), b"existing WAL");
        std::fs::remove_file(sidecar).unwrap();
        let mut db = database.connection();
        db.batch("ALTER TABLE documents ADD CONSTRAINT reject_a CHECK (id <> 'a')")
            .unwrap();
        assert!(
            import_legacy_library(&source.file, &database.dsn)
                .unwrap_err()
                .to_string()
                .contains("PostgreSQL import failed")
        );
        assert!(library.recent().unwrap().is_empty());
        db.batch(
            "ALTER TABLE documents DROP CONSTRAINT reject_a;
                  ALTER TABLE documents DROP CONSTRAINT documents_head_revision",
        )
        .unwrap();
        assert!(
            import_legacy_library(&source.file, &database.dsn)
                .unwrap_err()
                .to_string()
                .contains("foreign keys")
        );
        database.library();
        assert_eq!(
            import_legacy_library(&source.file, &database.dsn)
                .unwrap()
                .revisions,
            3
        );
    }
}
