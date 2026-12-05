//! Small owning wrapper around libpq. SQL is internal; values are bound
//! separately. Driver diagnostics are deliberately never exposed.
use std::borrow::Cow;
use std::ffi::{CStr, CString, c_char, c_int};
use std::ptr::{self, NonNull};

use pq_sys as pq;

#[derive(Debug)]
pub(crate) struct Error;

pub(crate) struct Connection(NonNull<pq::PGconn>);

pub(crate) enum Param<'a> {
    Text(&'a str),
    Bytes(&'a [u8]),
    Int(i64),
}

impl<'a> From<&'a str> for Param<'a> {
    fn from(text: &'a str) -> Self {
        Self::Text(text)
    }
}

impl<'a> From<&'a String> for Param<'a> {
    fn from(text: &'a String) -> Self {
        Self::Text(text)
    }
}

pub(crate) const WRITER_LOCK: &str = "
    SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(
        'rocx.webapp_library:' || pg_catalog.current_schema(), 0
    ))";

unsafe extern "C" fn discard_notice(_: *mut std::ffi::c_void, _: *const c_char) {}

impl Connection {
    pub(crate) fn open(dsn: &str) -> Result<Self, Error> {
        if dsn.trim().is_empty() {
            return Err(Error);
        }
        let dsn = CString::new(dsn).map_err(|_| Error)?;
        let keys = [
            c"dbname".as_ptr(),
            c"connect_timeout".as_ptr(),
            c"client_encoding".as_ptr(),
            ptr::null(),
        ];
        let values = [dsn.as_ptr(), c"3".as_ptr(), c"UTF8".as_ptr(), ptr::null()];
        // libpq expands the first dbname parameter as either a URI or a
        // keyword DSN; subsequent parameters override the expanded values.
        // SAFETY: both arrays are NULL-terminated, and all strings remain
        // valid through the call. The returned connection belongs to us.
        let conn = unsafe { pq::PQconnectdbParams(keys.as_ptr(), values.as_ptr(), 1) };
        let conn = Self(NonNull::new(conn).ok_or(Error)?);
        // SAFETY: this connection is exclusively owned; the callback is
        // static and does not use its context pointer or message.
        unsafe {
            if pq::PQstatus(conn.0.as_ptr()) != pq::ConnStatusType::CONNECTION_OK {
                return Err(Error);
            }
            pq::PQsetNoticeProcessor(conn.0.as_ptr(), Some(discard_notice), ptr::null_mut());
        }
        Ok(conn)
    }

    pub(crate) fn batch(&mut self, sql: &str) -> Result<(), Error> {
        let sql = CString::new(sql).map_err(|_| Error)?;
        // SAFETY: the connection is exclusively borrowed and the SQL is
        // NUL-terminated. The returned result is independent of conn.
        ResultSet::from_raw(unsafe { pq::PQexec(self.0.as_ptr(), sql.as_ptr()) })?;
        Ok(())
    }

    pub(crate) fn query(&mut self, sql: &str, args: &[Param<'_>]) -> Result<ResultSet, Error> {
        let sql = CString::new(sql).map_err(|_| Error)?;
        let data: Vec<_> = args
            .iter()
            .map(|value| match value {
                Param::Text(value) => CString::new(*value)
                    .map(|value| Cow::Owned(value.into_bytes_with_nul()))
                    .map_err(|_| Error),
                Param::Bytes(value) => Ok(Cow::Borrowed(*value)),
                Param::Int(value) => Ok(Cow::Owned(value.to_be_bytes().to_vec())),
            })
            .collect::<Result<_, _>>()?;
        let values: Vec<_> = data.iter().map(|value| value.as_ptr().cast()).collect();
        let lengths: Vec<_> = data
            .iter()
            .map(|value| c_int::try_from(value.len()).map_err(|_| Error))
            .collect::<Result<_, _>>()?;
        let formats: Vec<_> = args
            .iter()
            .map(|value| (!matches!(value, Param::Text(_))) as c_int)
            .collect();
        let count = c_int::try_from(args.len()).map_err(|_| Error)?;
        // SAFETY: conn is exclusively borrowed; the arrays hold count valid
        // entries throughout the call. Text parameters are NUL-terminated.
        // SQL determines the argument types; request binary result columns.
        ResultSet::from_raw(unsafe {
            pq::PQexecParams(
                self.0.as_ptr(),
                sql.as_ptr(),
                count,
                ptr::null(),
                values.as_ptr(),
                lengths.as_ptr(),
                formats.as_ptr(),
                1,
            )
        })
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: unique owning pointer allocated by libpq.
        unsafe { pq::PQfinish(self.0.as_ptr()) };
    }
}

pub(crate) struct ResultSet(NonNull<pq::PGresult>);

impl ResultSet {
    fn from_raw(raw: *mut pq::PGresult) -> Result<Self, Error> {
        let result = Self(NonNull::new(raw).ok_or(Error)?);
        // SAFETY: result holds a live libpq result.
        match unsafe { pq::PQresultStatus(result.0.as_ptr()) } {
            pq::ExecStatusType::PGRES_COMMAND_OK | pq::ExecStatusType::PGRES_TUPLES_OK => {
                Ok(result)
            }
            _ => Err(Error),
        }
    }

    pub(crate) fn len(&self) -> c_int {
        // SAFETY: result holds a live libpq result.
        unsafe { pq::PQntuples(self.0.as_ptr()) }
    }

    pub(crate) fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        (0..self.len()).map(|index| Row {
            result: self,
            index,
        })
    }

    pub(crate) fn affected(&self) -> Result<u64, Error> {
        // SAFETY: PQcmdTuples returns a NUL-terminated string owned by result.
        unsafe { CStr::from_ptr(pq::PQcmdTuples(self.0.as_ptr())) }
            .to_str()
            .map_err(|_| Error)?
            .parse()
            .map_err(|_| Error)
    }
}

impl Drop for ResultSet {
    fn drop(&mut self) {
        // SAFETY: unique owning pointer allocated by libpq.
        unsafe { pq::PQclear(self.0.as_ptr()) };
    }
}

pub(crate) struct Row<'a> {
    result: &'a ResultSet,
    index: c_int,
}

impl<'a> Row<'a> {
    pub(crate) fn bytes(&self, column: c_int) -> Result<&'a [u8], Error> {
        let ptr = self.result.0.as_ptr();
        // SAFETY: index comes only from rows() and column is bounds-checked.
        // PQgetvalue is valid for the lifetime of the parent result.
        unsafe {
            if column < 0
                || column >= pq::PQnfields(ptr)
                || pq::PQgetisnull(ptr, self.index, column) != 0
            {
                return Err(Error);
            }
            let data = pq::PQgetvalue(ptr, self.index, column);
            let len = pq::PQgetlength(ptr, self.index, column);
            Ok(std::slice::from_raw_parts(data.cast(), len as usize))
        }
    }

    pub(crate) fn text(&self, column: c_int) -> Result<&'a str, Error> {
        std::str::from_utf8(self.bytes(column)?).map_err(|_| Error)
    }

    pub(crate) fn int(&self, column: c_int) -> Result<i64, Error> {
        Ok(i64::from_be_bytes(
            self.bytes(column)?.try_into().map_err(|_| Error)?,
        ))
    }
}
