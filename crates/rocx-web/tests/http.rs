use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Cursor, Read, Write},
    net::{Shutdown, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

// Authored outside rocx with python-docx; includes a table, formatting and a header.
const SOURCE: &[u8] = include_bytes!("fixtures/preserving.docx");
const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

struct Server {
    address: String,
    child: Child,
}

impl Server {
    fn start() -> Self {
        let assets =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../javascript/experimental-layout/demo");
        let mut child = Command::new(env!("CARGO_BIN_EXE_rocx-web"))
            .arg("--port")
            .arg("0")
            .arg("--assets")
            .arg(assets)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut startup = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut startup)
            .unwrap();
        let address = startup
            .strip_prefix("Open http://")
            .unwrap()
            .split('/')
            .next()
            .unwrap()
            .to_owned();
        Self { address, child }
    }

    fn request(&self, method: &str, path: &str, content_type: &str, body: &[u8]) -> Reply {
        self.raw(&format!("{method} {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
            self.address, body.len()), body)
    }

    fn raw(&self, headers: &str, body: &[u8]) -> Reply {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream.write_all(headers.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        let end = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let mut headers = std::str::from_utf8(&response[..end]).unwrap().split("\r\n");
        let status = headers
            .next()
            .unwrap()
            .split(' ')
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let headers = headers
            .map(|line| line.split_once(": ").unwrap())
            .map(|(key, value)| (key.to_ascii_lowercase(), value.to_owned()))
            .collect();
        Reply {
            status,
            headers,
            bytes: response[end + 4..].to_vec(),
        }
    }

    fn core(&self, action: &str, payload: Value) -> Reply {
        self.request(
            "POST",
            &format!("/api/core/{action}"),
            "application/json",
            payload.to_string().as_bytes(),
        )
    }

    fn open(&self) -> Value {
        self.request("POST", "/api/core/open", DOCX, SOURCE)
            .json(200)
    }

    fn download(&self, method: &str, opening: &Value, revision: &Value) -> Reply {
        self.request(
            method,
            &format!(
                "/api/core/download?opening={}&revision={}",
                opening.as_str().unwrap(),
                revision.as_str().unwrap()
            ),
            "",
            b"",
        )
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Reply {
    status: u16,
    headers: BTreeMap<String, String>,
    bytes: Vec<u8>,
}

impl Reply {
    fn json(self, expected: u16) -> Value {
        assert_eq!(
            self.status,
            expected,
            "{}",
            String::from_utf8_lossy(&self.bytes)
        );
        assert_eq!(self.headers["cache-control"], "no-store");
        assert_eq!(self.headers["x-content-type-options"], "nosniff");
        serde_json::from_slice(&self.bytes).unwrap()
    }
}

fn row<'a>(model: &'a Value, text: &str) -> &'a Value {
    model["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["text"] == text)
        .unwrap()
}

fn key(model: &Value) -> Value {
    json!({"opening": model["opening"], "revision": model["revision"]})
}

fn package(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut part = archive.by_index(index).unwrap();
            let name = part.name().unwrap().into_owned();
            let mut data = Vec::new();
            part.read_to_end(&mut data).unwrap();
            (name, data)
        })
        .collect()
}

fn write(model: &Value, before: &str, after: &str) -> Value {
    json!({
        "opening": model["opening"], "revision": model["revision"], "sourceSha256": model["sourceSha256"],
        "row": row(model, before)["id"], "expectedOld": before, "text": after,
    })
}

#[test]
fn review_accept_and_history_retain_exact_packages() {
    let server = Server::start();
    let original = server.open();
    assert_eq!(original["originalRevision"], original["revision"]);
    assert_eq!(
        original["sourceSha256"],
        format!("{:x}", Sha256::digest(SOURCE))
    );
    assert_eq!(row(&original, "Patch me")["candidate"], true);
    let get = |model: &Value| server.download("GET", &model["opening"], &model["revision"]);
    let head = server.download("HEAD", &original["opening"], &original["revision"]);
    assert_eq!(head.status, 200);
    assert!(head.bytes.is_empty());
    assert_eq!(head.headers["content-length"], SOURCE.len().to_string());
    assert_eq!(
        head.headers["content-disposition"],
        "attachment; filename=\"proposal.docx\""
    );
    assert_eq!(head.headers["content-type"], DOCX);
    let selection = server.core("selection", json!({
        "opening": original["opening"], "revision": original["revision"], "sourceSha256": original["sourceSha256"],
        "row": row(&original, "Patch me")["id"], "start": 0, "end": 5, "expectedOld": "Patch",
    })).json(200);
    let preview = server
        .core(
            "preview",
            json!({"selection": selection["selection"], "replacement": "Review 🌱"}),
        )
        .json(200);
    assert_eq!(preview["before"], "Patch");
    assert_eq!(preview["after"], "Review 🌱");
    assert_eq!(get(&original).bytes, SOURCE);
    let accept = json!({
        "opening": original["opening"], "revision": original["revision"], "preview": preview["preview"],
        "outputSha256": preview["outputSha256"],
    });
    let edited = server.core("accept", accept.clone()).json(200);
    assert_eq!(edited["sourceSha256"], preview["outputSha256"]);
    assert_eq!(row(&edited, "Review 🌱 me")["writeCandidate"], true);
    server.core("accept", accept).json(409);
    let download = get(&edited);
    assert_eq!(download.status, 200);
    assert_eq!(
        preview["outputSha256"],
        format!("{:x}", Sha256::digest(&download.bytes))
    );
    let mut before = package(SOURCE);
    let mut after = package(&download.bytes);
    assert_ne!(
        before.remove("word/document.xml"),
        after.remove("word/document.xml")
    );
    assert_eq!(before, after);
    let history = server.core("history", key(&edited)).json(200);
    assert_eq!(history["entries"][0]["revision"], edited["revision"]);
    assert_eq!(history["entries"][1]["original"], true);
    let restored = server.core("restore", json!({
        "opening": edited["opening"], "revision": edited["revision"], "target": original["revision"],
    })).json(200);
    assert_ne!(restored["revision"], original["revision"]);
    assert_eq!(get(&restored).bytes, SOURCE);
    let undo = server.core("undo", key(&restored)).json(200);
    assert_eq!(get(&undo).bytes, download.bytes);
    assert_eq!(get(&original).bytes, SOURCE);
}

#[test]
fn direct_write_conflict_and_scalar_selection_do_not_change_the_original() {
    let server = Server::start();
    let original = server.open();
    let edited = server
        .core("write", write(&original, "Patch me", "🌱 Seed me"))
        .json(200);
    server
        .core("write", write(&original, "Patch me", "Stale"))
        .json(409);
    server
        .core("write", write(&edited, "🌱 Seed me", "Two\nlines"))
        .json(422);
    let unchanged = server
        .core("write", write(&edited, "🌱 Seed me", "🌱 Seed me"))
        .json(200);
    assert_eq!(unchanged, edited);
    let response = server.core("selection", json!({
        "opening": edited["opening"], "revision": edited["revision"], "sourceSha256": edited["sourceSha256"],
        "row": row(&edited, "🌱 Seed me")["id"], "start": 2, "end": 6, "expectedOld": "Seed",
    })).json(200);
    assert!(response["selection"].is_string());
    let undo = server.core("undo", key(&edited)).json(200);
    assert_eq!(
        server
            .download("GET", &undo["opening"], &undo["revision"])
            .bytes,
        SOURCE
    );
}

#[test]
fn protected_routes_reject_ambiguous_requests_and_escaped_asset_traversal() {
    let server = Server::start();
    assert_eq!(server.request("GET", "/", "", b"").status, 200);
    server
        .request("GET", "/%2e%2e/README.md", "", b"")
        .json(404);
    server
        .raw(
            "GET /api/core/download HTTP/1.1\r\nHost: example.invalid\r\n\r\n",
            b"",
        )
        .json(403);
    server.raw(&format!("POST /api/core/history HTTP/1.1\r\nHost: {}\r\nOrigin: https://example.invalid\r\n\r\n", server.address), b"").json(403);
    server.raw(&format!("POST /api/core/history HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n", server.address), b"{}").json(400);
    server
        .request(
            "POST",
            "/api/core/history",
            "application/json",
            br#"{"opening":"a","opening":"b","revision":"c"}"#,
        )
        .json(400);
    server
        .request("GET", "/api/core/download?opening=a&revision=%Z0", "", b"")
        .json(400);
    let method = server.request("PUT", "/api/library/save", "", b"");
    assert_eq!(method.status, 405);
    assert_eq!(method.headers["allow"], "POST");
    let method = server.request("POST", "/api/core/download", "", b"");
    assert_eq!(method.status, 405);
    assert_eq!(method.headers["allow"], "GET, HEAD");
}
