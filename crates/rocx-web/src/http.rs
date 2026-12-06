//! Small single-request HTTP/1 host. Connections are always closed, and
//! protected APIs require the loopback authority and a same-origin browser.

use crate::{
    ApiError, Result,
    editor_services::{Action, EditorServices, PROOFREAD_MAX_BODY, REWRITE_MAX_BODY},
    json as wire,
    session::{Bytes, Sessions},
};
use percent_encoding::percent_decode_str;
use rocx::editor_demo::{self, MAX_DOCX, MAX_JSON, TextModel};
use rocx_library::{Library, LibraryError, Save};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const JSON: &str = "application/json; charset=utf-8";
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
    library: Option<Library>,
    services: Option<EditorServices>,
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
        library: load_library(),
        services: EditorServices::from_env()?,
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
    println!("Open http://{address}/ (Ctrl-C to stop)");
    for stream in listener.incoming() {
        // A bounded queue and fixed worker pool prevent slow readers from
        // allocating arbitrary numbers of threads or request bodies.
        let _ = send.try_send(stream?);
    }
    Ok(())
}

fn load_library() -> Option<Library> {
    let dsn = env::var_os("ROCX_DATABASE_URL")?;
    if dsn.to_str().is_some_and(|dsn| dsn.trim().is_empty()) {
        return None;
    }
    let library = dsn.to_str().and_then(|dsn| Library::new(dsn).ok());
    if library.is_none() {
        eprintln!(
            "Document library unavailable: check PostgreSQL and ROCX_DATABASE_URL. Editing and downloads remain available."
        );
    }
    library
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
        let payload = wire::object(&request.body(reader, MAX_JSON)?)?;
        return library_action(state, action, &payload);
    }
    match (request.method, path) {
        ("GET" | "HEAD", "/api/sample") => Ok(Response::json(200, json!(editor_demo::sample()))),
        ("POST", "/api/open") => {
            let data = request.body(reader, MAX_DOCX)?;
            Ok(match editor_demo::open_docx(&data) {
                Ok(model) => Response::json(200, json!(model)),
                Err(error) => text_copy_error(error),
            })
        }
        ("POST", "/api/export") => {
            request.content_type("application/json")?;
            let bytes = request.body(reader, MAX_JSON)?;
            let model = export_model(&bytes)?;
            Ok(match editor_demo::export_docx(&model) {
                Ok(bytes) => Response::docx(bytes.into(), false),
                Err(error) => text_copy_error(error),
            })
        }
        ("GET" | "HEAD", "/api/rewrite/status") => {
            request.origin(state)?;
            service_call(state, Action::RewriteStatus, b"")
        }
        ("POST", "/api/rewrite") => {
            request.origin(state)?;
            request.content_type("application/json")?;
            let body = request.body(reader, REWRITE_MAX_BODY)?;
            validate_rewrite(&body)?;
            service_call(state, Action::Rewrite, &body)
        }
        ("POST", "/api/language/check") => {
            request.origin(state)?;
            request.content_type("application/json")?;
            no_query(query)?;
            let body = request.body(reader, PROOFREAD_MAX_BODY)?;
            let payload = wire::object(&body)?;
            if wire::fields(&payload, &["text", "language"], &[]).is_err() {
                return Err(ApiError(400, "Expected text and language."));
            }
            let text = payload["text"]
                .as_str()
                .filter(|text| !text.trim().is_empty() && !invalid_xml(text))
                .ok_or(ApiError(400, "Expected nonblank document text."))?;
            if !matches!(
                payload["language"].as_str(),
                Some("en-US" | "en-GB" | "de-DE")
            ) {
                return Err(ApiError(400, "Choose a supported proofreading language."));
            }
            if text.encode_utf16().count() > 20_000 {
                return Err(ApiError(
                    413,
                    "Check a shorter passage (20,000 UTF-16 units per request).",
                ));
            }
            service_call(state, Action::Proofread, &body)
        }
        ("GET" | "HEAD", _) => asset(&state.assets, path),
        ("POST", _) => Err(ApiError(404, "Not found.")),
        _ => Err(ApiError(501, "Method not implemented.")),
    }
}

fn validate_rewrite(body: &[u8]) -> Result<()> {
    const FIELDS: &str = "Expected an object with text and instruction.";
    let payload = wire::object(body).map_err(|error| {
        if error.1 == "Expected a JSON object." {
            ApiError(400, FIELDS)
        } else {
            error
        }
    })?;
    if wire::fields(&payload, &["text", "instruction"], &[]).is_err() {
        return Err(ApiError(400, FIELDS));
    }
    let checked = |name: &str, limit| {
        payload[name].as_str().filter(|text| {
            !text.trim().is_empty() && text.chars().count() <= limit && !invalid_xml(text)
        })
    };
    let text = checked("text", 8_000).ok_or(ApiError(
        400,
        "text must be nonblank plain text of at most 8000 characters.",
    ))?;
    checked("instruction", 1_000).ok_or(ApiError(
        400,
        "instruction must be nonblank plain text of at most 1000 characters.",
    ))?;
    if text.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
        return Err(ApiError(400, "Select text within one paragraph."));
    }
    Ok(())
}

fn export_model(bytes: &[u8]) -> Result<TextModel> {
    let parsed: Value =
        serde_json::from_slice(bytes).map_err(|_| ApiError(400, "Expected valid UTF-8 JSON."))?;
    let fields = parsed
        .as_object()
        .filter(|payload| wire::fields(payload, &["title", "paragraphs"], &[]).is_ok())
        .ok_or(ApiError(
            400,
            "Expected an object with title and paragraphs.",
        ))?;
    let bad_types = || {
        ApiError(
            400,
            "Expected a title string and an array of paragraph strings.",
        )
    };
    let title = fields["title"].as_str().ok_or_else(bad_types)?;
    let paragraphs = fields["paragraphs"].as_array().ok_or_else(bad_types)?;
    if paragraphs.len() > editor_demo::MAX_PARAGRAPHS {
        return Err(ApiError(400, "At most 2000 paragraphs are supported."));
    }
    let paragraphs = paragraphs
        .iter()
        .map(|value| {
            value.as_str().map(str::to_owned).ok_or(ApiError(
                400,
                "Title and paragraphs must contain only valid DOCX text.",
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(TextModel {
        title: title.to_owned(),
        paragraphs,
    })
}

fn text_copy_error(error: rocx::Error) -> Response {
    if let rocx::Error::Validation(message) = error {
        Response::json(400, json!({"error": message}))
    } else {
        Response::error(ApiError(400, "Invalid DOCX package."))
    }
}

fn invalid_xml(text: &str) -> bool {
    text.contains(|c| matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}'))
}

fn library_action(state: &State, action: &str, payload: &wire::Object) -> Result<Response> {
    let library = state
        .library
        .as_ref()
        .ok_or(ApiError(503, LIBRARY_UNAVAILABLE))?;
    let invalid = |key: &str| {
        ApiError(
            400,
            match key {
                "document" => "Invalid document",
                "base" => "Invalid base revision",
                "revision" => "Invalid revision",
                "requestId" => "Invalid requestId",
                _ => "Invalid document name",
            },
        )
    };
    let string = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| invalid(key))
    };
    let nullable = |key: &str| {
        if payload.get(key) == Some(&Value::Null) {
            Ok(None)
        } else {
            string(key).map(Some)
        }
    };
    let response: std::result::Result<Value, LibraryError> = match action {
        "list" => {
            if !payload.is_empty() {
                return Err(ApiError(400, "Expected an empty JSON object."));
            }
            library
                .recent()
                .map(|documents| json!({"documents": documents}))
        }
        "history" => {
            if wire::fields(payload, &["document"], &[]).is_err() {
                return Err(ApiError(400, "Expected document."));
            }
            library
                .history(string("document")?)
                .map(|revisions| json!({"revisions": revisions}))
        }
        "restore" => {
            if wire::fields(payload, &["document", "base", "revision", "requestId"], &[]).is_err() {
                return Err(ApiError(
                    400,
                    "Expected document, base, revision and requestId.",
                ));
            }
            library
                .restore(
                    string("document")?,
                    string("base")?,
                    string("revision")?,
                    string("requestId")?,
                )
                .map(|saved| json!(saved))
        }
        "open" => {
            wire::fields(payload, &["document"], &[])?;
            let mut sessions = state.sessions.lock().expect("session lock");
            match library.load(string("document")?) {
                Ok((saved, original, current)) => {
                    let model = sessions.open_pair(original.into(), current.into())?;
                    Ok(json!({"model": model, "saved": saved}))
                }
                Err(error) => Err(error),
            }
        }
        "save" => {
            let mut sessions = state.sessions.lock().expect("session lock");
            let (original, data) = sessions.save_bytes(payload)?;
            // Hold the same lock as edits until the database acknowledges
            // exactly the validated revision. Transient handles never leave.
            library
                .save(Save {
                    document: nullable("document")?,
                    base: nullable("base")?,
                    name: string("name")?,
                    request_id: string("requestId")?,
                    original: Some(&original),
                    data: &data,
                })
                .map(|saved| json!(saved))
        }
        _ => return Err(ApiError(404, "Not found.")),
    };
    Ok(match response {
        Ok(value) => Response::json(200, value),
        Err(error) if error.status >= 500 => {
            Response::error(ApiError(error.status, LIBRARY_UNAVAILABLE))
        }
        Err(error) => Response::json(error.status, json!({"error": error.message})),
    })
}

fn service_call(state: &State, action: Action, body: &[u8]) -> Result<Response> {
    let unavailable = match action {
        Action::Proofread => ApiError(
            503,
            "The proofreading service is unavailable. Try again shortly.",
        ),
        _ => ApiError(503, "Rewrite is unavailable."),
    };
    let services = state
        .services
        .as_ref()
        .ok_or(ApiError(unavailable.0, unavailable.1))?;
    let is_rewrite = matches!(action, Action::Rewrite);
    match services.call(action, body) {
        Ok((status, payload)) => Ok(Response::json(status, payload)),
        Err(error) if is_rewrite && timeout(&error) => {
            Err(ApiError(504, "The rewrite provider timed out."))
        }
        Err(_) => Err(unavailable),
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
            411 => "Length Required",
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
