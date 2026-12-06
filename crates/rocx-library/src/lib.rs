//! PostgreSQL-backed, single-user saved document library for the web editor.
//!
//! The DSN and its search path are trusted service configuration. The first
//! schema on that path must exist; the library creates its tables there.
use std::fmt::{self, Write};

use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use pg::{Connection, Param, Row, WRITER_LOCK};

#[cfg(feature = "legacy-import")]
pub mod migration;
mod pg;
#[cfg(test)]
mod tests;

pub const MAX_DOCX: usize = 2 * 1024 * 1024;
const MAX_NAME_BYTES: usize = 255;
const MAX_ID_LENGTH: usize = 128;
const META: &str = "r.document, r.id, r.name, r.sha256";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryError {
    pub status: u16,
    pub message: String,
}

impl LibraryError {
    fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LibraryError {}

impl From<pg::Error> for LibraryError {
    fn from(_: pg::Error) -> Self {
        Self::new(503, "Document library is unavailable")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Metadata {
    pub document: String,
    pub revision: String,
    pub name: String,
    pub sha256: String,
}

impl Metadata {
    fn read(row: &Row<'_>) -> Result<Self, pg::Error> {
        Ok(Self {
            document: row.text(0)?.into(),
            revision: row.text(1)?.into(),
            name: row.text(2)?.into(),
            sha256: row.text(3)?.into(),
        })
    }
}

pub struct Save<'a> {
    pub document: Option<&'a str>,
    pub base: Option<&'a str>,
    pub name: &'a str,
    pub request_id: &'a str,
    pub original: Option<&'a [u8]>,
    pub data: &'a [u8],
}

#[derive(Clone)]
pub struct Library {
    dsn: String,
}

impl Library {
    /// Connect and initialize the deployed schema without modifying its rows.
    pub fn new(dsn: &str) -> Result<Self, LibraryError> {
        let library = Self { dsn: dsn.into() };
        library.transaction(true, |db| {
            db.batch(include_str!("schema.sql"))?;
            Ok(())
        })?;
        Ok(library)
    }

    fn transaction<T>(
        &self,
        write: bool,
        run: impl FnOnce(&mut Connection) -> Result<T, LibraryError>,
    ) -> Result<T, LibraryError> {
        let mut db = Connection::open(&self.dsn)?;
        // Receipt lookup must see transactions that committed while this
        // transaction waited for the per-schema lock.
        db.batch(
            "BEGIN ISOLATION LEVEL READ COMMITTED;
             SET LOCAL statement_timeout = '5s';
             SET LOCAL lock_timeout = '2s';",
        )?;
        if write {
            db.batch("SET LOCAL synchronous_commit = on")?;
            db.batch(WRITER_LOCK)?;
        }
        let result = run(&mut db)?;
        db.batch("COMMIT")?;
        Ok(result)
    }

    /// Create with original bytes, or advance a head without changing its original.
    /// Exact retries return the original receipt even after another save.
    pub fn save(&self, save: Save<'_>) -> Result<Metadata, LibraryError> {
        let Save {
            document,
            base,
            name,
            request_id,
            original,
            data,
        } = save;
        validate_id(Some(request_id), "requestId")?;
        if document.is_some() {
            validate_id(document, "document")?;
            validate_id(base, "base revision")?;
        } else if base.is_some() {
            return Err(LibraryError::new(
                400,
                "A new document cannot have a base revision",
            ));
        }
        if !valid_name(name) {
            return Err(LibraryError::new(400, "Invalid document name"));
        }

        let digest = validated_digest(data, "Document data")?;
        let original = if document.is_none() {
            Some(original.unwrap_or_default())
        } else {
            original
        };
        let original_digest = original
            .map(|bytes| validated_digest(bytes, "Original data"))
            .transpose()?;
        let fingerprint = fingerprint(&[
            document,
            base,
            Some(name),
            original_digest.as_deref(),
            Some(&digest),
        ]);

        self.transaction(true, |db| {
            if let Some(saved) = receipt(db, request_id, &fingerprint)? {
                return Ok(saved);
            }

            if let Some(document) = document {
                let (previous, stored_original) =
                    check_head(db, document, base.unwrap_or_default())?;
                if original_digest
                    .as_deref()
                    .is_some_and(|original| original != stored_original)
                {
                    return Err(LibraryError::new(409, "Original data cannot be changed"));
                }
                store_blob(db, &digest, data)?;
                let (seq, saved) = append(db, document, name, &digest, request_id, &fingerprint)?;
                advance(db, document, previous, seq)?;
                Ok(saved)
            } else {
                let document = identifier();
                let (original, original_digest) = original
                    .zip(original_digest.as_deref())
                    .expect("new documents have original data");
                store_blob(db, original_digest, original)?;
                store_blob(db, &digest, data)?;
                let (seq, saved) = append(db, &document, name, &digest, request_id, &fingerprint)?;
                db.query(
                    "INSERT INTO documents(id, original, head) VALUES ($1, $2, $3)",
                    &[(&document).into(), original_digest.into(), Param::Int(seq)],
                )?;
                Ok(saved)
            }
        })
    }

    /// List heads newest-first without reading blob data.
    pub fn recent(&self) -> Result<Vec<Metadata>, LibraryError> {
        self.transaction(false, |db| {
            Ok(db
                .query(
                    &format!(
                        "SELECT {META} FROM documents AS d
                         JOIN revisions AS r ON r.seq = d.head ORDER BY d.head DESC"
                    ),
                    &[],
                )?
                .rows()
                .map(|row| Metadata::read(&row))
                .collect::<Result<_, _>>()?)
        })
    }

    /// List durable revisions newest-first; the first entry is the head.
    pub fn history(&self, document: &str) -> Result<Vec<Metadata>, LibraryError> {
        validate_id(Some(document), "document")?;
        self.transaction(false, |db| {
            let result = db.query(
                &format!(
                    "SELECT {META} FROM revisions AS r WHERE r.document = $1 ORDER BY r.seq DESC"
                ),
                &[document.into()],
            )?;
            if result.len() == 0 {
                return Err(not_found());
            }
            Ok(result
                .rows()
                .map(|row| Metadata::read(&row))
                .collect::<Result<_, _>>()?)
        })
    }

    /// Append a receipt pointing at a saved blob; exact retries replay it.
    pub fn restore(
        &self,
        document: &str,
        base: &str,
        revision: &str,
        request_id: &str,
    ) -> Result<Metadata, LibraryError> {
        validate_id(Some(document), "document")?;
        validate_id(Some(base), "base revision")?;
        validate_id(Some(revision), "revision")?;
        validate_id(Some(request_id), "requestId")?;
        let fingerprint =
            fingerprint(&[Some("restore"), Some(document), Some(base), Some(revision)]);
        self.transaction(true, |db| {
            if let Some(saved) = receipt(db, request_id, &fingerprint)? {
                return Ok(saved);
            }
            let (previous, _) = check_head(db, document, base)?;
            let source = db.query(
                "SELECT name, sha256 FROM revisions WHERE document = $1 AND id = $2",
                &[document.into(), revision.into()],
            )?;
            let row = source
                .rows()
                .next()
                .ok_or_else(|| LibraryError::new(404, "Saved revision not found"))?;
            let (seq, saved) = append(
                db,
                document,
                row.text(0)?,
                row.text(1)?,
                request_id,
                &fingerprint,
            )?;
            advance(db, document, previous, seq)?;
            Ok(saved)
        })
    }

    /// Load the head metadata, uploaded original, and exact saved DOCX.
    pub fn load(&self, document: &str) -> Result<(Metadata, Vec<u8>, Vec<u8>), LibraryError> {
        validate_id(Some(document), "document")?;
        self.transaction(false, |db| {
            let result = db.query(
                &format!(
                    "SELECT {META}, original.data, current.data FROM documents AS d
                     JOIN revisions AS r ON r.seq = d.head
                     JOIN blobs AS original ON original.sha256 = d.original
                     JOIN blobs AS current ON current.sha256 = r.sha256 WHERE d.id = $1"
                ),
                &[document.into()],
            )?;
            let row = result.rows().next().ok_or_else(not_found)?;
            Ok((
                Metadata::read(&row)?,
                row.bytes(4)?.to_vec(),
                row.bytes(5)?.to_vec(),
            ))
        })
    }
}

fn valid_id(value: &str) -> bool {
    (1..=MAX_ID_LENGTH).contains(&value.len())
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

fn validate_id(value: Option<&str>, label: &str) -> Result<(), LibraryError> {
    if !value.is_some_and(valid_id) {
        return Err(LibraryError::new(400, format!("Invalid {label}")));
    }
    Ok(())
}

fn valid_name(value: &str) -> bool {
    value.len() <= MAX_NAME_BYTES
        && !value.trim().is_empty()
        && !value
            .chars()
            .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
}

fn sha256(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn validated_digest(data: &[u8], label: &str) -> Result<String, LibraryError> {
    if data.is_empty() {
        return Err(LibraryError::new(
            400,
            format!("{label} must be nonempty bytes"),
        ));
    }
    if data.len() > MAX_DOCX {
        return Err(LibraryError::new(
            413,
            format!("{label} exceeds the {MAX_DOCX}-byte limit"),
        ));
    }
    Ok(sha256(data))
}

// Preserve the exact compact, ensure_ascii=True JSON fingerprint used by
// deployed Python writers, including lowercase UTF-16 surrogate escapes.
fn fingerprint(fields: &[Option<&str>]) -> String {
    let mut payload = String::from("[");
    for (index, value) in fields.iter().enumerate() {
        if index != 0 {
            payload.push(',');
        }
        let Some(value) = value else {
            payload.push_str("null");
            continue;
        };
        payload.push('"');
        for c in value.encode_utf16() {
            match c {
                0x22 => payload.push_str("\\\""),
                0x5c => payload.push_str("\\\\"),
                0x20..=0x7e => payload.push(char::from(c as u8)),
                // Control characters are rejected before fingerprinting.
                _ => write!(payload, "\\u{c:04x}").expect("writing to a String"),
            }
        }
        payload.push('"');
    }
    payload.push(']');
    sha256(payload.as_bytes())
}

fn identifier() -> String {
    Uuid::new_v4().simple().to_string()
}

fn not_found() -> LibraryError {
    LibraryError::new(404, "Document not found")
}

fn stale() -> LibraryError {
    LibraryError::new(409, "Stale base revision")
}

fn receipt(
    db: &mut Connection,
    request_id: &str,
    fingerprint: &str,
) -> Result<Option<Metadata>, LibraryError> {
    let result = db.query(
        &format!("SELECT {META}, r.fingerprint FROM revisions AS r WHERE r.request_id = $1"),
        &[request_id.into()],
    )?;
    let Some(row) = result.rows().next() else {
        return Ok(None);
    };
    if row.text(4)? != fingerprint {
        return Err(LibraryError::new(
            409,
            "requestId already used for a different write",
        ));
    }
    Ok(Some(Metadata::read(&row)?))
}

fn check_head(
    db: &mut Connection,
    document: &str,
    base: &str,
) -> Result<(i64, String), LibraryError> {
    let result = db.query(
        "SELECT d.head, d.original, r.id FROM documents AS d
         JOIN revisions AS r ON r.seq = d.head WHERE d.id = $1",
        &[document.into()],
    )?;
    let row = result.rows().next().ok_or_else(not_found)?;
    if row.text(2)? != base {
        return Err(stale());
    }
    Ok((row.int(0)?, row.text(1)?.into()))
}

fn append(
    db: &mut Connection,
    document: &str,
    name: &str,
    digest: &str,
    request_id: &str,
    fingerprint: &str,
) -> Result<(i64, Metadata), LibraryError> {
    let revision = identifier();
    let result = db.query(
        "INSERT INTO revisions(id, document, name, sha256, request_id, fingerprint)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING seq",
        &[
            (&revision).into(),
            document.into(),
            name.into(),
            digest.into(),
            request_id.into(),
            fingerprint.into(),
        ],
    )?;
    let seq = result.rows().next().ok_or(pg::Error)?.int(0)?;
    Ok((
        seq,
        Metadata {
            document: document.into(),
            revision,
            name: name.into(),
            sha256: digest.into(),
        },
    ))
}

fn advance(
    db: &mut Connection,
    document: &str,
    previous: i64,
    seq: i64,
) -> Result<(), LibraryError> {
    let result = db.query(
        "UPDATE documents SET head = $1 WHERE id = $2 AND head = $3",
        &[Param::Int(seq), document.into(), Param::Int(previous)],
    )?;
    if result.affected()? != 1 {
        return Err(stale());
    }
    Ok(())
}

fn store_blob(db: &mut Connection, digest: &str, data: &[u8]) -> Result<(), pg::Error> {
    db.query(
        "INSERT INTO blobs(sha256, data) VALUES ($1, $2) ON CONFLICT(sha256) DO NOTHING",
        &[digest.into(), Param::Bytes(data)],
    )?;
    Ok(())
}
