//! Small single-request HTTP/1 host. Connections are always closed, and
//! protected APIs require the loopback authority and a same-origin browser.

use crate::{
    ApiError, Result, json as wire,
    session::{Bytes, MAX_DOCX, Sessions},
};
use percent_encoding::percent_decode_str;
use serde_json::json;
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const JSON: &str = "application/json; charset=utf-8";
const MAX_JSON: usize = 256 * 1024;
const MAX_QUERY: usize = 2048;
const MAX_HEADERS: usize = 16 * 1024;
const CONNECTIONS: usize = 16;
const IO_TIMEOUT: Duration = Duration::from_secs(10);
const LIBRARY_UNAVAILABLE: &str =
    "The document library is unavailable. Download your DOCX to keep your changes.";
const CORE_JSON: &[&str] = &[
    "selection",
    "preview",
    "accept",
    "write",
    "format",
    "undo",
    "history",
    "restore",
];
const LIBRARY: &[&str] = &["list", "history", "save", "restore", "open"];

struct State {
    authority: String,
    origin: String,
    assets: PathBuf,
    sessions: Mutex<Sessions>,
}

/// Serve an existing loopback listener and the selected Svelte asset directory.
pub fn serve(listener: TcpListener, assets: impl AsRef<Path>) -> io::Result<()> {
    let address = listener.local_addr()?;
    if address.ip() != Ipv4Addr::LOCALHOST {
        return Err(io::Error::other("editor must listen on 127.0.0.1"));
    }
    let authority = address.to_string();
    let origin = if address.port() == 80 {
        "http://127.0.0.1".into()
    } else {
        format!("http://{authority}")
    };
    let state = Arc::new(State {
        authority,
        origin,
        assets: assets.as_ref().canonicalize()?,
        sessions: Mutex::default(),
    });
    let (send, queue) = mpsc::sync_channel(CONNECTIONS);
    let queue = Arc::new(Mutex::new(queue));
    for _ in 0..CONNECTIONS {
        let (state, queue) = (state.clone(), queue.clone());
        std::thread::spawn(move || {
            loop {
                let accepted = queue.lock().expect("connection queue lock").recv();
                let Ok(stream) = accepted else {
                    break;
                };
                let _ = handle_connection(stream, &state);
            }
        });
    }
    for stream in listener.incoming() {
        // A bounded queue and fixed worker pool prevent slow readers from
        // allocating arbitrary numbers of threads or request bodies.
        let _ = send.try_send(stream?);
    }
    Ok(())
}

fn handle_connection(mut stream: TcpStream, state: &State) -> io::Result<()> {
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut reader = BufReader::new(&mut stream);
    let response = match read_headers(&mut reader) {
        Ok(bytes) => {
            let mut headers = [httparse::EMPTY_HEADER; 64];
            let mut request = httparse::Request::new(&mut headers);
            match request.parse(&bytes) {
                Ok(httparse::Status::Complete(_)) => {
                    let method = request.method.unwrap_or_default();
                    let target = request.path.unwrap_or_default();
                    let request = Request {
                        method,
                        target,
                        headers: request.headers,
                    };
                    let reply = route(&request, state, &mut reader).unwrap_or_else(Response::error);
                    return reply.write(&mut stream, method == "HEAD");
                }
                _ => Response::error(ApiError(400, "Invalid HTTP request.")),
            }
        }
        Err(err) => Response::error(err),
    };
    response.write(&mut stream, false)
}

fn set_deadline(reader: &BufReader<&mut TcpStream>, deadline: Instant) -> io::Result<()> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(io::Error::from(io::ErrorKind::TimedOut));
    }
    reader.get_ref().set_read_timeout(Some(remaining))
}

fn timeout(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
    )
}

fn read_headers(reader: &mut BufReader<&mut TcpStream>) -> Result<Vec<u8>> {
    let deadline = Instant::now() + IO_TIMEOUT;
    let mut bytes = Vec::new();
    let mut line_start = 0;
    let failure = |err: io::Error| {
        if timeout(&err) {
            ApiError(408, "Timed out reading request headers.")
        } else {
            ApiError(400, "Invalid HTTP request.")
        }
    };
    loop {
        set_deadline(reader, deadline).map_err(failure)?;
        let available = reader.fill_buf().map_err(failure)?;
        if available.is_empty() {
            return Err(ApiError(400, "Incomplete request headers."));
        }
        let take = available
            .iter()
            .position(|&b| b == b'\n')
            .map_or(available.len(), |i| i + 1);
        if take > MAX_HEADERS - bytes.len() {
            return Err(ApiError(431, "Request headers exceed the size limit."));
        }
        bytes.extend_from_slice(&available[..take]);
        reader.consume(take);
        if bytes.last() == Some(&b'\n') {
            if matches!(&bytes[line_start..], b"\r\n" | b"\n") {
                return Ok(bytes);
            }
            line_start = bytes.len();
        }
    }
}

struct Request<'a> {
    method: &'a str,
    target: &'a str,
    headers: &'a [httparse::Header<'a>],
}

impl<'a> Request<'a> {
    fn values(&self, name: &str) -> impl Iterator<Item = &'a [u8]> {
        self.headers
            .iter()
            .filter(move |header| header.name.eq_ignore_ascii_case(name))
            .map(|header| header.value)
    }

    fn single(&self, name: &str) -> Option<&'a [u8]> {
        let mut values = self.values(name);
        let value = values.next()?;
        values.next().is_none().then_some(value)
    }

    fn allowed(&self, name: &str, expected: &[&[u8]], absent: bool) -> bool {
        let mut values = self.values(name);
        match values.next() {
            Some(value) => expected.contains(&value) && values.next().is_none(),
            None => absent,
        }
    }

    fn origin(&self, state: &State) -> Result<()> {
        if !self.allowed("Host", &[state.authority.as_bytes()], false)
            && !(state.origin == "http://127.0.0.1" && self.allowed("Host", &[b"127.0.0.1"], false))
            || !self.allowed("Origin", &[state.origin.as_bytes()], true)
            || !self.allowed("Sec-Fetch-Site", &[b"same-origin", b"none"], true)
        {
            return Err(ApiError(
                403,
                "Only the local editor origin can access this API.",
            ));
        }
        Ok(())
    }

    fn content_type(&self, expected: &'static str) -> Result<&'a str> {
        self.single("Content-Type").and_then(|value| std::str::from_utf8(value).ok())
            .filter(|value| value.split(';').next().is_some_and(|mime| mime.trim().eq_ignore_ascii_case(expected)))
            .ok_or(ApiError(415, if expected == DOCX {
                "Expected application/vnd.openxmlformats-officedocument.wordprocessingml.document."
            } else { "Expected application/json." }))
    }

    fn body(&self, reader: &mut BufReader<&mut TcpStream>, limit: usize) -> Result<Vec<u8>> {
        let length = self
            .single("Content-Length")
            .filter(|_| self.values("Transfer-Encoding").next().is_none())
            .ok_or(ApiError(
                400,
                "Expected one Content-Length and no transfer encoding.",
            ))?;
        if length.is_empty() || !length.iter().all(u8::is_ascii_digit) {
            return Err(ApiError(400, "Invalid Content-Length."));
        }
        let size = length
            .iter()
            .try_fold(0usize, |n, c| {
                n.checked_mul(10)?
                    .checked_add(usize::from(c - b'0'))
                    .filter(|&n| n <= limit)
            })
            .ok_or(ApiError(413, "Request body exceeds the size limit."))?;
        if self.allowed("Expect", &[b"100-continue"], false) {
            reader
                .get_mut()
                .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
                .map_err(|_| ApiError(400, "Incomplete request body."))?;
        }
        let deadline = Instant::now() + IO_TIMEOUT;
        let mut bytes = vec![0; size];
        let mut start = 0;
        let failure = |err: io::Error| {
            if timeout(&err) {
                ApiError(408, "Timed out reading request body.")
            } else {
                ApiError(400, "Incomplete request body.")
            }
        };
        while start < size {
            set_deadline(reader, deadline).map_err(failure)?;
            let count = reader.read(&mut bytes[start..]).map_err(failure)?;
            if count == 0 {
                return Err(ApiError(400, "Incomplete request body."));
            }
            start += count;
        }
        Ok(bytes)
    }
}

fn route(
    request: &Request<'_>,
    state: &State,
    reader: &mut BufReader<&mut TcpStream>,
) -> Result<Response> {
    let (path, query) = request
        .target
        .split_once('?')
        .map_or((request.target, None), |(path, query)| (path, Some(query)));
    if let Some(action) = path.strip_prefix("/api/core/") {
        request.origin(state)?;
        if action == "download" {
            if !matches!(request.method, "GET" | "HEAD") {
                return Ok(Response::method("GET, HEAD"));
            }
            let (opening, revision) = download_query(query.unwrap_or_default())?;
            let output = state
                .sessions
                .lock()
                .expect("session lock")
                .download(&opening, &revision)?;
            return Ok(Response::docx(output, true));
        }
        if action != "open" && !CORE_JSON.contains(&action) {
            return Err(ApiError(404, "Not found."));
        }
        if request.method != "POST" {
            return Ok(Response::method("POST"));
        }
        no_query(query)?;
        let model = if action == "open" {
            request.content_type(DOCX)?;
            let bytes = request.body(reader, MAX_DOCX)?;
            state.sessions.lock().expect("session lock").open(bytes)?
        } else {
            request.content_type("application/json")?;
            let payload = wire::object(&request.body(reader, MAX_JSON)?)?;
            state
                .sessions
                .lock()
                .expect("session lock")
                .action(action, payload)?
        };
        return Ok(Response::json(200, model));
    }
    if let Some(action) = path.strip_prefix("/api/library/") {
        request.origin(state)?;
        if !LIBRARY.contains(&action) {
            return Err(ApiError(404, "Not found."));
        }
        if request.method != "POST" {
            return Ok(Response::method("POST"));
        }
        no_query(query)?;
        let content = request.content_type("application/json")?;
        if content.split(';').skip(1).any(|parameter| {
            parameter.split_once('=').is_some_and(|(name, value)| {
                name.trim().eq_ignore_ascii_case("charset")
                    && !value.trim().trim_matches('"').eq_ignore_ascii_case("utf-8")
            })
        }) {
            return Err(ApiError(415, "Expected UTF-8 JSON."));
        }
        wire::object(&request.body(reader, MAX_JSON)?)?;
        return Err(ApiError(503, LIBRARY_UNAVAILABLE));
    }
    match (request.method, path) {
        ("GET" | "HEAD", "/api/rewrite/status") => {
            request.origin(state)?;
            Err(ApiError(503, "Rewrite is unavailable."))
        }
        ("POST", "/api/rewrite") => {
            request.origin(state)?;
            Err(ApiError(503, "Rewrite is unavailable."))
        }
        ("POST", "/api/language/check") => {
            request.origin(state)?;
            Err(ApiError(503, "LanguageTool is unavailable."))
        }
        ("GET" | "HEAD", _) => asset(&state.assets, path),
        ("POST", _) => Err(ApiError(404, "Not found.")),
        _ => Err(ApiError(501, "Method not implemented.")),
    }
}

fn no_query(query: Option<&str>) -> Result<()> {
    if query.is_some() {
        return Err(ApiError(
            400,
            "POST endpoints do not accept a query string.",
        ));
    }
    Ok(())
}

fn download_query(query: &str) -> Result<(String, String)> {
    let invalid = || ApiError(400, "Expected exactly one opening and one revision.");
    if query.len() > MAX_QUERY || !query.is_ascii() || !valid_percent(query) {
        return Err(invalid());
    }
    let (mut opening, mut revision) = (None, None);
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(invalid)?;
        let key = decode_query(key).ok_or_else(invalid)?;
        let value = decode_query(value).ok_or_else(invalid)?;
        if value.trim().is_empty() {
            return Err(invalid());
        }
        match key.as_str() {
            "opening" if opening.is_none() => opening = Some(value),
            "revision" if revision.is_none() => revision = Some(value),
            _ => return Err(invalid()),
        }
    }
    opening.zip(revision).ok_or_else(invalid)
}

fn decode_query(value: &str) -> Option<String> {
    percent_decode_str(&value.replace('+', " "))
        .decode_utf8()
        .ok()
        .map(|s| s.into_owned())
}

fn valid_percent(value: &str) -> bool {
    value.bytes().enumerate().all(|(i, c)| {
        c != b'%'
            || value
                .as_bytes()
                .get(i + 1..i + 3)
                .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
    })
}

fn asset(root: &Path, path: &str) -> Result<Response> {
    let missing = || ApiError(404, "Not found.");
    let path = percent_decode_str(path)
        .decode_utf8()
        .map_err(|_| missing())?;
    if !path.starts_with('/')
        || path
            .split('/')
            .any(|component| matches!(component, "." | ".."))
    {
        return Err(missing());
    }
    let relative = path.trim_start_matches('/');
    let path = root.join(if relative.is_empty() {
        "index.html"
    } else {
        relative
    });
    let resolved = path.canonicalize().map_err(|_| missing())?;
    if !resolved.starts_with(root) || !resolved.is_file() {
        return Err(missing());
    }
    let data = fs::read(&resolved).map_err(|_| missing())?;
    let content_type = match resolved
        .extension()
        .and_then(|c| c.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("css") => "text/css; charset=utf-8",
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("wasm") => "application/wasm",
        Some("woff2") => "font/woff2",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    };
    Ok(Response {
        status: 200,
        content_type,
        data: data.into(),
        no_store: false,
        attachment: false,
        allow: None,
    })
}

struct Response {
    status: u16,
    content_type: &'static str,
    data: Bytes,
    no_store: bool,
    attachment: bool,
    allow: Option<&'static str>,
}

impl Response {
    fn json(status: u16, value: serde_json::Value) -> Self {
        Self {
            status,
            content_type: JSON,
            data: value.to_string().into_bytes().into(),
            no_store: true,
            attachment: false,
            allow: None,
        }
    }

    fn docx(data: Bytes, no_store: bool) -> Self {
        Self {
            status: 200,
            content_type: DOCX,
            data,
            no_store,
            attachment: true,
            allow: None,
        }
    }

    fn error(error: ApiError) -> Self {
        Self::json(error.0, error.json())
    }

    fn method(allowed: &'static str) -> Self {
        Self {
            allow: Some(allowed),
            ..Self::json(405, json!({"error": "Method not allowed."}))
        }
    }

    fn write(self, stream: &mut TcpStream, head: bool) -> io::Result<()> {
        let reason = match self.status {
            200 => "OK",
            400 => "Bad Request",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            408 => "Request Timeout",
            409 => "Conflict",
            413 => "Request Entity Too Large",
            415 => "Unsupported Media Type",
            422 => "Unprocessable Entity",
            431 => "Request Header Fields Too Large",
            500 => "Internal Server Error",
            501 => "Not Implemented",
            502 => "Bad Gateway",
            503 => "Service Unavailable",
            504 => "Gateway Timeout",
            _ => "Unknown",
        };
        let mut output = io::BufWriter::new(stream);
        write!(
            output,
            "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
            self.status,
            self.content_type,
            self.data.len()
        )?;
        if self.no_store {
            output.write_all(b"Cache-Control: no-store\r\n")?;
        }
        if self.attachment {
            output.write_all(b"Content-Disposition: attachment; filename=\"proposal.docx\"\r\n")?;
        }
        if let Some(allow) = self.allow {
            write!(output, "Allow: {allow}\r\n")?;
        }
        output.write_all(b"\r\n")?;
        if !head {
            output.write_all(&self.data)?;
        }
        output.flush()
    }
}
