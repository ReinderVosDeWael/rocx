//! Offline import of the former SQLite library into an initialized and empty
//! PostgreSQL library. No SQLite support is linked into the editor.
use std::fmt::{self, Write};
use std::path::Path;

use rusqlite::{Connection as Sqlite, OpenFlags};

use crate::pg::{self, Connection, Param, ResultSet, WRITER_LOCK};
use crate::{fingerprint, sha256, valid_id, valid_name};

const MAX_LEGACY_BLOB: i64 = 2 * 1024 * 1024;
const MISSING_DSN: &str = "Set ROCX_DATABASE_URL to an initialized, empty PostgreSQL library";

#[derive(Debug)]
pub struct MigrationError(&'static str);

impl fmt::Display for MigrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for MigrationError {}

impl From<rusqlite::Error> for MigrationError {
    fn from(_: rusqlite::Error) -> Self {
        Self("Cannot read a valid legacy library")
    }
}

impl From<pg::Error> for MigrationError {
    fn from(_: pg::Error) -> Self {
        Self("PostgreSQL import failed; check the target connection and schema")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Counts {
    pub blobs: i64,
    pub documents: i64,
    pub revisions: i64,
}

#[derive(Clone, Copy)]
enum Table {
    Blobs,
    Revisions,
    Documents,
}

// Revisions defer their document reference. Documents must see their actual
// head revision at insertion time.
const COPY_ORDER: [Table; 3] = [Table::Blobs, Table::Revisions, Table::Documents];

impl Table {
    fn source(self) -> &'static str {
        match self {
            Self::Blobs => "SELECT sha256, data FROM blobs ORDER BY sha256 COLLATE BINARY",
            Self::Documents => {
                "SELECT id, original, head FROM documents ORDER BY id COLLATE BINARY"
            }
            Self::Revisions => {
                "
                SELECT r.seq, r.id, r.document, r.name, r.sha256, r.request_id, r.fingerprint,
                       lag(r.id) OVER (PARTITION BY r.document ORDER BY r.seq), d.original
                FROM revisions AS r JOIN documents AS d ON d.id = r.document
                ORDER BY r.seq"
            }
        }
    }

    fn insert(self) -> &'static str {
        match self {
            Self::Blobs => "INSERT INTO blobs(sha256, data) VALUES ($1, $2)",
            Self::Documents => "INSERT INTO documents(id, original, head) VALUES ($1, $2, $3)",
            Self::Revisions => {
                "
                INSERT INTO revisions(seq, id, document, name, sha256, request_id, fingerprint)
                OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, $6, $7)"
            }
        }
    }

    fn cursor(self) -> &'static str {
        match self {
            Self::Blobs => r#"
                DECLARE verify_import BINARY NO SCROLL CURSOR FOR
                SELECT sha256, data FROM blobs ORDER BY sha256 COLLATE "C""#,
            Self::Documents => r#"
                DECLARE verify_import BINARY NO SCROLL CURSOR FOR
                SELECT id, original, head FROM documents ORDER BY id COLLATE "C""#,
            Self::Revisions => "
                DECLARE verify_import BINARY NO SCROLL CURSOR FOR
                SELECT seq, id, document, name, sha256, request_id, fingerprint FROM revisions ORDER BY seq",
        }
    }

    fn row(self, row: &rusqlite::Row<'_>) -> Result<Vec<Value>, MigrationError> {
        match self {
            Self::Blobs => {
                let digest: String = row.get(0)?;
                let data: Vec<u8> = row.get(1)?;
                if sha256(&data) != digest {
                    return Err(MigrationError("Legacy blob SHA-256 mismatch"));
                }
                Ok(vec![Value::Text(digest), Value::Bytes(data)])
            }
            Self::Documents => {
                let id: String = row.get(0)?;
                let original = row.get(1)?;
                let head = row.get(2)?;
                if !valid_id(&id) || head < 1 {
                    return Err(MigrationError("Legacy document has an invalid ID or head"));
                }
                Ok(vec![
                    Value::Text(id),
                    Value::Text(original),
                    Value::Int(head),
                ])
            }
            Self::Revisions => {
                let seq = row.get(0)?;
                let id: String = row.get(1)?;
                let document: String = row.get(2)?;
                let name: String = row.get(3)?;
                let digest: String = row.get(4)?;
                let request_id: String = row.get(5)?;
                let stored_fingerprint: String = row.get(6)?;
                let base: Option<String> = row.get(7)?;
                let original: String = row.get(8)?;
                if seq < 1 || !valid_id(&id) || !valid_id(&request_id) || !valid_name(&name) {
                    return Err(MigrationError("Legacy revision has invalid metadata"));
                }
                let matches_receipt = |old| {
                    fingerprint(&[
                        base.as_ref().map(|_| document.as_str()),
                        base.as_deref(),
                        Some(&name),
                        old,
                        Some(&digest),
                    ]) == stored_fingerprint
                };
                // Update retries may have omitted or repeated the original.
                if !(matches_receipt(Some(&original)) || base.is_some() && matches_receipt(None)) {
                    return Err(MigrationError(
                        "Legacy revision has an invalid save receipt fingerprint",
                    ));
                }
                Ok(vec![
                    Value::Int(seq),
                    Value::Text(id),
                    Value::Text(document),
                    Value::Text(name),
                    Value::Text(digest),
                    Value::Text(request_id),
                    Value::Text(stored_fingerprint),
                ])
            }
        }
    }
}

enum Value {
    Text(String),
    Bytes(Vec<u8>),
    Int(i64),
}

impl Value {
    fn param(&self) -> Param<'_> {
        match self {
            Self::Text(s) => Param::Text(s),
            Self::Bytes(b) => Param::Bytes(b),
            Self::Int(n) => Param::Int(*n),
        }
    }

    fn matches(&self, row: &pg::Row<'_>, col: i32) -> Result<bool, pg::Error> {
        Ok(match self {
            Self::Text(s) => row.text(col)? == s,
            Self::Bytes(b) => row.bytes(col)? == b,
            Self::Int(n) => row.int(col)? == *n,
        })
    }
}

fn open_source(source: &Path) -> Result<Sqlite, MigrationError> {
    let inaccessible = MigrationError("Cannot read a valid legacy library");
    let source = source.canonicalize().map_err(|_| inaccessible)?;
    if !source.is_file() {
        return Err(MigrationError("Legacy library must be a regular file"));
    }
    // Immutable mode never recovers or detects concurrent writes. Only an
    // offline, cleanly closed file is a supported source.
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut sidecar = source.as_os_str().to_owned();
        sidecar.push(suffix);
        match std::fs::symlink_metadata(sidecar) {
            Ok(_) => {
                return Err(MigrationError(
                    "Legacy library has journal sidecars; close it cleanly first",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(MigrationError("Cannot read a valid legacy library")),
        }
    }
    #[cfg(windows)]
    let filename = {
        let path = source.to_string_lossy();
        if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
            format!("//{}", unc.replace('\\', "/"))
        } else {
            format!(
                "/{}",
                path.strip_prefix(r"\\?\")
                    .unwrap_or(&path)
                    .replace('\\', "/")
            )
        }
    };
    #[cfg(windows)]
    let filename = filename.as_bytes();
    #[cfg(not(windows))]
    let filename = source.as_os_str().as_encoded_bytes();

    let mut uri = String::from("file:");
    for &byte in filename {
        if byte.is_ascii_alphanumeric() || b"/:-_.~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            write!(uri, "%{byte:02X}").expect("writing to a String");
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    let db = Sqlite::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    db.execute_batch("PRAGMA query_only = ON; PRAGMA trusted_schema = OFF; BEGIN;")?;
    Ok(db)
}

fn validate_source(db: &Sqlite) -> Result<(), MigrationError> {
    let tables: i64 = db.query_row(
        "SELECT count(*) FROM pragma_table_list
         WHERE schema = 'main' AND type = 'table' AND name IN ('blobs', 'documents', 'revisions')",
        [],
        |row| row.get(0),
    )?;
    if tables != 3 {
        return Err(MigrationError("Unrecognized legacy library schema"));
    }
    let integrity: String = db.query_row("PRAGMA main.integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        return Err(MigrationError("Legacy database failed its integrity check"));
    }

    let broken: bool = db.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM documents AS d
             LEFT JOIN blobs AS b ON b.sha256 = d.original
             LEFT JOIN (SELECT document, max(seq) AS latest FROM revisions GROUP BY document) AS r
                ON r.document = d.id
             WHERE b.sha256 IS NULL OR r.latest IS NULL OR d.head IS NOT r.latest
             UNION ALL
             SELECT 1 FROM revisions AS r
             LEFT JOIN documents AS d ON d.id = r.document
             LEFT JOIN blobs AS b ON b.sha256 = r.sha256
             WHERE d.id IS NULL OR b.sha256 IS NULL
         )",
        [],
        |row| row.get(0),
    )?;
    if broken {
        return Err(MigrationError(
            "Legacy library has invalid revision or blob references",
        ));
    }
    let bad_blob: bool = db.query_row(
        "SELECT EXISTS (SELECT 1 FROM blobs WHERE typeof(data) != 'blob' OR length(data) NOT BETWEEN 1 AND ?)",
        [MAX_LEGACY_BLOB],
        |row| row.get(0),
    )?;
    if bad_blob {
        return Err(MigrationError(
            "Legacy library contains an invalid blob size or type",
        ));
    }
    Ok(())
}

fn validate_destination(db: &mut Connection) -> Result<(), MigrationError> {
    let identity = db.query(
        "SELECT attidentity = 'a' AND atttypid = 'pg_catalog.int8'::regtype
         FROM pg_catalog.pg_attribute
         WHERE attrelid = 'revisions'::regclass AND attname = 'seq' AND NOT attisdropped",
        &[],
    )?;
    if identity.rows().next().map(|row| row.bytes(0)).transpose()? != Some(&[1]) {
        return Err(MigrationError(
            "Destination does not have the current library identity",
        ));
    }
    let links = db.query(
        "SELECT conrelid::regclass::text, confrelid::regclass::text,
                ARRAY(SELECT a.attname::text
                      FROM unnest(conkey) WITH ORDINALITY AS k(num, pos)
                      JOIN pg_catalog.pg_attribute AS a
                        ON a.attrelid = conrelid AND a.attnum = k.num
                      ORDER BY k.pos)::text,
                ARRAY(SELECT a.attname::text
                      FROM unnest(confkey) WITH ORDINALITY AS k(num, pos)
                      JOIN pg_catalog.pg_attribute AS a
                        ON a.attrelid = confrelid AND a.attnum = k.num
                      ORDER BY k.pos)::text,
                condeferred
         FROM pg_catalog.pg_constraint
         WHERE contype = 'f' AND convalidated
           AND conrelid IN ('documents'::regclass, 'revisions'::regclass)",
        &[],
    )?;
    let actual = links
        .rows()
        .map(|row| {
            Ok((
                row.text(0)?,
                row.text(1)?,
                row.text(2)?,
                row.text(3)?,
                row.bytes(4)? == [1],
            ))
        })
        .collect::<Result<Vec<_>, pg::Error>>()?;
    let expected = [
        ("documents", "blobs", "{original}", "{sha256}", false),
        (
            "documents",
            "revisions",
            "{id,head}",
            "{document,seq}",
            false,
        ),
        ("revisions", "blobs", "{sha256}", "{sha256}", false),
        ("revisions", "documents", "{document}", "{id}", true),
    ];
    if !expected.iter().all(|link| actual.contains(link)) {
        return Err(MigrationError(
            "Destination does not have the current library foreign keys",
        ));
    }
    Ok(())
}

const COUNTS: &str = "SELECT (SELECT count(*) FROM blobs), (SELECT count(*) FROM documents),
                            (SELECT count(*) FROM revisions)";

fn pg_counts(db: &mut Connection) -> Result<Counts, pg::Error> {
    let result = db.query(COUNTS, &[])?;
    let row = result.rows().next().ok_or(pg::Error)?;
    Ok(Counts {
        blobs: row.int(0)?,
        documents: row.int(1)?,
        revisions: row.int(2)?,
    })
}

fn verify(
    table: Table,
    source: &Sqlite,
    destination: &mut Connection,
) -> Result<(), MigrationError> {
    let mismatch = || MigrationError("Destination rows differ from the source");
    destination.batch(table.cursor())?;
    let mut statement = source.prepare(table.source())?;
    let mut left = statement.query([])?;
    loop {
        // Bound readback memory even when every row is a maximum-sized blob.
        let batch: ResultSet = destination.query("FETCH FORWARD 8 FROM verify_import", &[])?;
        if batch.len() == 0 {
            if left.next()?.is_some() {
                return Err(mismatch());
            }
            break;
        }
        for right in batch.rows() {
            let values = table.row(left.next()?.ok_or_else(mismatch)?)?;
            for (col, expected) in values.iter().enumerate() {
                if !expected.matches(&right, col as i32)? {
                    return Err(mismatch());
                }
            }
        }
    }
    destination.batch("CLOSE verify_import")?;
    Ok(())
}

/// Import once into initialized, empty Library tables; return committed counts.
pub fn import_legacy_library(source: &Path, dsn: &str) -> Result<Counts, MigrationError> {
    if dsn.trim().is_empty() {
        return Err(MigrationError(MISSING_DSN));
    }
    let source = open_source(source)?;
    validate_source(&source)?;
    let counts = source.query_row(COUNTS, [], |row| {
        Ok(Counts {
            blobs: row.get(0)?,
            documents: row.get(1)?,
            revisions: row.get(2)?,
        })
    })?;
    let mut destination = Connection::open(dsn)?;
    destination
        .batch("BEGIN ISOLATION LEVEL READ COMMITTED; SET LOCAL synchronous_commit = on;")?;
    let result = destination.query(
        "SELECT COALESCE(pg_catalog.quote_ident(pg_catalog.current_schema()), '')",
        &[],
    )?;
    let schema = result.rows().next().ok_or(pg::Error)?.text(0)?;
    if schema.is_empty() {
        return Err(MigrationError(
            "Destination must have an initialized library schema",
        ));
    }
    destination.query(
        "SELECT pg_catalog.set_config('search_path', $1, true)",
        &[schema.into()],
    )?;
    destination.batch(WRITER_LOCK)?;
    destination.batch("LOCK TABLE blobs, documents, revisions IN SHARE ROW EXCLUSIVE MODE")?;
    validate_destination(&mut destination)?;
    if pg_counts(&mut destination)?
        != (Counts {
            blobs: 0,
            documents: 0,
            revisions: 0,
        })
    {
        return Err(MigrationError("Destination library is not empty"));
    }

    for table in COPY_ORDER {
        let mut statement = source.prepare(table.source())?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let values = table.row(row)?;
            let params: Vec<_> = values.iter().map(Value::param).collect();
            destination.query(table.insert(), &params)?;
        }
    }
    destination.batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    if pg_counts(&mut destination)? != counts {
        return Err(MigrationError(
            "Destination row counts differ from the source",
        ));
    }
    for table in COPY_ORDER {
        verify(table, &source, &mut destination)?;
    }
    if counts.revisions != 0 {
        let result = destination.query("SELECT max(seq) FROM revisions", &[])?;
        let last = result.rows().next().ok_or(pg::Error)?.int(0)?;
        let next = last
            .checked_add(1)
            .ok_or(MigrationError("Legacy revision sequence is exhausted"))?;
        // RESTART, unlike setval(), rolls back if the import does not commit.
        destination.batch(&format!(
            "ALTER TABLE revisions ALTER COLUMN seq RESTART WITH {next}"
        ))?;
    }
    destination.batch("COMMIT")?;
    Ok(counts)
}
