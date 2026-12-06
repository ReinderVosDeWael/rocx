use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Cursor, Read, Write},
    net::{Shutdown, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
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
        Self::with_config(&[])
    }

    fn with_config(env: &[(&str, &str)]) -> Self {
        let assets =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../javascript/experimental-layout/demo");
        let mut child = Command::new(env!("CARGO_BIN_EXE_rocx-web"))
            .env_remove("ROCX_DATABASE_URL")
            .env_remove("ROCX_EDITOR_SERVICES_URL")
            .env_remove("ROCX_EDITOR_SERVICES_TOKEN")
            .envs(env.iter().copied())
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
            .set_read_timeout(Some(Duration::from_secs(30)))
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

    fn library(&self, action: &str, payload: Value) -> Reply {
        self.request(
            "POST",
            &format!("/api/library/{action}"),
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

#[test]
fn plain_copy_round_trips_and_ignores_other_stories() {
    let server = Server::start();
    assert_eq!(
        server.request("GET", "/api/sample", "", b"").json(200)["title"],
        "A Seed Library for Maple Branch"
    );
    let projection = server.request("POST", "/api/open", DOCX, SOURCE).json(200);
    assert_eq!(
        projection,
        json!({"title":"","paragraphs":["Patch me","Unrelated bold","","Untouched cell"]})
    );
    let authored = json!({"title": "Report", "paragraphs": ["", "  Café 🍃\tline\nnext", " "]});
    let response = server.request(
        "POST",
        "/api/export",
        "application/json",
        authored.to_string().as_bytes(),
    );
    assert_eq!(response.status, 200);
    assert_eq!(response.headers["content-type"], DOCX);
    assert_eq!(
        response.headers["content-disposition"],
        "attachment; filename=\"proposal.docx\""
    );
    let raw_parts = package(&response.bytes);
    assert!(!raw_parts.contains_key("word/header1.xml"));
    assert_eq!(
        server
            .request("POST", "/api/open", DOCX, &response.bytes)
            .json(200),
        authored
    );
    server
        .request("POST", "/api/open", DOCX, b"not a package")
        .json(400);
}

fn format(model: &Value, text: &str, start: usize, end: usize, kind: &str, value: Value) -> Value {
    json!({
        "opening": model["opening"], "revision": model["revision"], "sourceSha256": model["sourceSha256"],
        "row": row(model, text)["id"], "start": start, "end": end, "kind": kind, "value": value,
    })
}

#[test]
fn native_formatting_splits_only_selected_run_and_keeps_direct_layout() {
    let server = Server::start();
    let original = server.open();
    let edited = server
        .core(
            "format",
            format(&original, "Patch me", 0, 5, "bold", json!(true)),
        )
        .json(200);
    assert_eq!(
        row(&edited, "Patch me")["spans"],
        json!([
            {"start":0,"end":5,"bold":true,"italic":false},
            {"start":5,"end":8,"bold":false,"italic":false},
        ])
    );
    let repeated = server
        .core(
            "format",
            format(&edited, "Patch me", 0, 5, "bold", json!(true)),
        )
        .json(200);
    assert_eq!(repeated, edited);
    server
        .core(
            "format",
            format(&original, "Patch me", 0, 5, "italic", json!(true)),
        )
        .json(409);
    let part = server.download("GET", &edited["opening"], &edited["revision"]);
    let mut after = package(&part.bytes);
    let xml = String::from_utf8(after.remove("word/document.xml").unwrap()).unwrap();
    let tree = roxmltree::Document::parse(&xml).unwrap();
    let formatted = tree
        .descendants()
        .find(|n| n.tag_name().name() == "t" && n.text() == Some("Patch"))
        .unwrap();
    assert!(
        formatted
            .parent()
            .unwrap()
            .descendants()
            .any(|n| n.tag_name().name() == "b")
    );
    let mut before = package(SOURCE);
    before.remove("word/document.xml");
    assert_eq!(before, after);
    let spaced = server
        .core(
            "format",
            format(
                &edited,
                "Patch me",
                0,
                0,
                "spacing",
                json!({"beforePt": 7.25, "lineMultiple": 1.15}),
            ),
        )
        .json(200);
    assert_eq!(
        row(&spaced, "Patch me")["spacing"],
        json!({"beforePt":7.25,"afterPt":null,"lineMultiple":1.15})
    );
    let style = server.core("format", format(&spaced, "Patch me", 0, 0, "createStyle", json!({"name":"Field Notes","basedOn":"Normal","fontSizePt":13.5,"color":"#244649"}))).json(200);
    let style_id = style["catalog"]["paragraphStyles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "Field Notes")
        .unwrap()["id"]
        .clone();
    let styled = server
        .core(
            "format",
            format(&style, "Patch me", 0, 0, "paragraphStyle", style_id.clone()),
        )
        .json(200);
    assert_eq!(row(&styled, "Patch me")["paragraphStyleId"], style_id);
    assert_eq!(row(&styled, "Patch me")["spacing"]["beforePt"], 7.25);
}

#[test]
fn guarded_bold_preserves_stored_underline_and_rejects_unproved_edits_atomically() {
    const GUARDED_SOURCE: &[u8] = include_bytes!("fixtures/guarded-format.docx");
    const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let server = Server::start();
    let original = server
        .request("POST", "/api/core/open", DOCX, GUARDED_SOURCE)
        .json(200);
    let rich = row(&original, "a🌱bc");
    assert_eq!(rich["formatCandidate"], true);
    assert_eq!(rich["textTools"]["spans"][0]["underline"], "thick");
    assert_eq!(
        rich["spans"],
        json!([{"start":0,"end":4,"bold":false,"italic":false}])
    );
    let mirror = row(&original, "Mirror indents");
    assert_eq!(
        mirror["writeCandidate"], true,
        "writing uses a separate native guard"
    );
    assert_eq!(mirror["formatCandidate"], false);
    assert!(mirror.get("textTools").is_none());

    let history = server.core("history", key(&original)).json(200);
    assert_eq!(history["entries"].as_array().unwrap().len(), 1);
    let download = |revision: &Value| {
        let reply = server.download("GET", &revision["opening"], &revision["revision"]);
        assert_eq!(reply.status, 200);
        reply.bytes
    };
    for (text, start, end) in [("a🌱bc", 1, 2), ("Mirror indents", 0, 14)] {
        server
            .core(
                "format",
                format(&original, text, start, end, "bold", json!(true)),
            )
            .json(422);
        assert_eq!(server.core("history", key(&original)).json(200), history);
        assert_eq!(download(&original), GUARDED_SOURCE);
    }
    assert_eq!(server.core("undo", key(&original)).json(200), original);

    let edited = server
        .core(
            "format",
            format(&original, "a🌱bc", 0, 4, "bold", json!(true)),
        )
        .json(200);
    assert_ne!(edited["revision"], original["revision"]);
    assert_eq!(edited["canUndo"], true);
    assert_eq!(
        row(&edited, "a🌱bc")["spans"],
        json!([{"start":0,"end":4,"bold":true,"italic":false}])
    );
    assert_eq!(
        row(&edited, "a🌱bc")["textTools"]["spans"][0]["underline"],
        "thick"
    );
    let committed = server.core("history", key(&edited)).json(200);
    assert_eq!(committed["entries"].as_array().unwrap().len(), 2);
    assert_eq!(committed["entries"][0]["revision"], edited["revision"]);
    server
        .core(
            "format",
            format(&original, "a🌱bc", 0, 4, "bold", json!(true)),
        )
        .json(409);
    let bytes = download(&edited);
    assert_eq!(
        edited["sourceSha256"],
        format!("{:x}", Sha256::digest(&bytes))
    );
    let mut after = package(&bytes);
    let main = String::from_utf8(after.remove("word/document.xml").unwrap()).unwrap();
    let xml = roxmltree::Document::parse(&main).unwrap();
    let run = xml
        .descendants()
        .find(|node| node.has_tag_name((WORD, "t")) && node.text() == Some("a🌱bc"))
        .unwrap()
        .parent()
        .unwrap();
    let props = run
        .children()
        .find(|node| node.has_tag_name((WORD, "rPr")))
        .unwrap();
    assert!(props.children().any(|node| node.has_tag_name((WORD, "b"))));
    assert!(props.children().any(
        |node| node.has_tag_name((WORD, "u")) && node.attribute((WORD, "val")) == Some("thick")
    ));
    assert!(
        xml.descendants()
            .any(|node| node.has_tag_name((WORD, "mirrorIndents")))
    );
    let mut before = package(GUARDED_SOURCE);
    before.remove("word/document.xml");
    assert_eq!(before, after);

    let undone = server.core("undo", key(&edited)).json(200);
    assert_ne!(undone["revision"], edited["revision"]);
    assert_eq!(undone["canUndo"], false);
    assert_eq!(undone["sourceSha256"], original["sourceSha256"]);
    assert_eq!(download(&undone), GUARDED_SOURCE);
}

#[test]
fn text_services_are_unavailable_without_configuration_but_editing_works() {
    let server = Server::start();
    server
        .request("GET", "/api/rewrite/status", "", b"")
        .json(503);
    let language = |text: &str| {
        let body = json!({"text": text, "language": "en-US"});
        server.request(
            "POST",
            "/api/language/check",
            "application/json",
            body.to_string().as_bytes(),
        )
    };
    language("🌱 This are incorrect.").json(503);
    language(&"🌱".repeat(10_001)).json(413);
    assert!(server.open()["opening"].is_string());
}

#[test]
fn list_tools_preserve_direct_layout_and_numbering_ownership() {
    let server = Server::start();
    let original = server.open();
    let apply = |model: &Value, text, value: Value| {
        server
            .core("format", format(model, text, 0, 0, "listTools", value))
            .json(200)
    };
    let aligned = apply(
        &original,
        "Patch me",
        json!({"command":"alignment","alignment":"center"}),
    );
    let indented = apply(
        &aligned,
        "Patch me",
        json!({"command":"indents","indents":{"leftPt":12.5,"firstLinePt":-3}}),
    );
    let tabbed = apply(
        &indented,
        "Patch me",
        json!({"command":"setTab","positionPt":36,"alignment":"right","leader":"dot"}),
    );
    let numbered = apply(
        &tabbed,
        "Patch me",
        json!({"command":"startList","style":"decimal"}),
    );
    assert_eq!(
        row(&numbered, "Patch me")["listTools"]["list"]["style"],
        "decimal"
    );
    assert_eq!(
        row(&numbered, "Patch me")["listTools"]["list"]["levels"],
        json!([1, 2, 3, 4, 5, 6, 7, 8, 9])
    );
    assert_eq!(
        row(&numbered, "Unrelated bold")["listTools"]["list"]["continueStyle"],
        "decimal"
    );
    let continued = apply(
        &numbered,
        "Unrelated bold",
        json!({"command":"continueList"}),
    );
    let leveled = apply(
        &continued,
        "Unrelated bold",
        json!({"command":"listLevel","level":2}),
    );
    let restarted = apply(&leveled, "Unrelated bold", json!({"command":"restartList"}));
    assert_eq!(
        row(&restarted, "Unrelated bold")["listTools"]["list"]["level"],
        2
    );
    let removed = apply(
        &restarted,
        "Unrelated bold",
        json!({"command":"removeList"}),
    );
    assert_eq!(
        row(&removed, "Unrelated bold")["listTools"]["list"]["hasDirectList"],
        false
    );
    let layout = &row(&removed, "Patch me")["listTools"];
    assert_eq!(layout["alignment"], "center");
    assert_eq!(layout["indents"]["leftPt"], 12.5);
    assert_eq!(
        layout["tabs"],
        json!([{"positionPt":36.0,"alignment":"right","leader":"dot"}])
    );
    let part = server.download("GET", &restarted["opening"], &restarted["revision"]);
    let pkg = package(&part.bytes);
    let main = String::from_utf8(pkg["word/document.xml"].clone()).unwrap();
    let n = String::from_utf8(pkg["word/numbering.xml"].clone()).unwrap();
    assert!(main.contains("w:numId w:val=\"1000\""));
    assert!(main.contains("w:numId w:val=\"1001\""));
    assert!(n.contains("w:startOverride w:val=\"1\""));
    assert_eq!(pkg["word/header1.xml"], package(SOURCE)["word/header1.xml"]);
}

#[test]
fn insert_tools_bind_bookmark_links_and_section_edits_without_changing_the_header() {
    let server = Server::start();
    let original = server.open();
    let apply = |model: &Value, text, start, end, value: Value| {
        server
            .core(
                "format",
                format(model, text, start, end, "insertTools", value),
            )
            .json(200)
    };
    let bookmarked = apply(
        &original,
        "Patch me",
        0,
        8,
        json!({"command":"bookmark","name":"Patch"}),
    );
    assert_eq!(
        bookmarked["catalog"]["insertTools"]["bookmarks"],
        json!(["Patch"])
    );
    let unsafe_target = format(
        &bookmarked,
        "Unrelated bold",
        14,
        14,
        "insertTools",
        json!({"command":"link","target":"https://user@example.test/","label":"unsafe"}),
    );
    server.core("format", unsafe_target).json(422);
    let linked = apply(
        &bookmarked,
        "Unrelated bold",
        14,
        14,
        json!({"command":"bookmarkLink","target":"Patch","label":"Go there"}),
    );
    let setup = apply(
        &linked,
        "",
        0,
        0,
        json!({"command":"pageSetup","size":"a4","orientation":"landscape","margins":"narrow"}),
    );
    let columns = apply(&setup, "", 0, 0, json!({"command":"columns","count":2}));
    let numbered = apply(
        &columns,
        "",
        0,
        0,
        json!({"command":"pageNumbering","start":3,"format":"lowerRoman"}),
    );
    let footer = apply(
        &numbered,
        "",
        0,
        0,
        json!({"command":"footer","text":"Native footer"}),
    );
    let section = &row(&footer, "")["insertTools"]["section"];
    assert_eq!(section["width"], 16838);
    assert_eq!(section["columns"], 2);
    assert_eq!(section["pageStart"], 3);
    assert_eq!(section["canCreateFooter"], false);
    let part = server.download("GET", &footer["opening"], &footer["revision"]);
    let pkg = package(&part.bytes);
    let main = String::from_utf8(pkg["word/document.xml"].clone()).unwrap();
    assert!(main.contains("w:anchor=\"Patch\"") && main.contains("w:name=\"Patch\""));
    assert!(
        pkg.iter()
            .any(|(name, bytes)| name.starts_with("word/rocx-footer")
                && String::from_utf8_lossy(bytes).contains("Native footer"))
    );
    assert_eq!(pkg["word/header1.xml"], package(SOURCE)["word/header1.xml"]);
}

#[test]
fn object_tools_use_physical_slots_and_preserve_the_existing_media() {
    const IMAGE_SOURCE: &[u8] = include_bytes!("fixtures/objects.docx");
    let server = Server::start();
    let object = |model: &Value, text, value: Value| {
        server.core("format", format(model, text, 0, 0, "objectTools", value))
    };
    let original = server.open();
    let table = "[Table — read-only]";
    assert_eq!(row(&original, table)["candidate"], false);
    assert!(
        row(&original, table)["objectTools"][0]["commands"]
            .as_array()
            .unwrap()
            .contains(&json!("appendTableRow"))
    );
    object(&original, table, json!({"command":"removeEmptyTableRow"})).json(422);
    let more_rows = object(&original, table, json!({"command":"appendTableRow"})).json(200);
    let more_cols = object(&more_rows, table, json!({"command":"appendTableColumn"})).json(200);
    assert_eq!(row(&more_cols, table)["objectTools"][0]["rows"], 2);
    assert_eq!(row(&more_cols, table)["objectTools"][0]["columns"], 2);
    let fixed = object(
        &more_cols,
        table,
        json!({"command":"setTableLayout","layout":"fixed"}),
    )
    .json(200);
    assert_eq!(row(&fixed, table)["objectTools"][0]["layout"], "fixed");
    let cut_row = object(&fixed, table, json!({"command":"removeEmptyTableRow"})).json(200);
    let cut_col = object(&cut_row, table, json!({"command":"removeEmptyTableColumn"})).json(200);
    assert_eq!(row(&cut_col, table)["objectTools"][0]["columns"], 1);
    let part = server.download("GET", &cut_col["opening"], &cut_col["revision"]);
    assert_eq!(
        package(&part.bytes)["word/header1.xml"],
        package(SOURCE)["word/header1.xml"]
    );

    let image = server
        .request("POST", "/api/core/open", DOCX, IMAGE_SOURCE)
        .json(200);
    let target = row(&image, "")["objectTools"][0]["target"].clone();
    assert!(target.is_number());
    let described = object(
        &image,
        "",
        json!({"command":"setImageAltText","target":target,"text":"Tiny sample"}),
    )
    .json(200);
    assert_eq!(
        row(&described, "")["objectTools"][0]["altText"],
        "Tiny sample"
    );
    let part = server.download("GET", &described["opening"], &described["revision"]);
    let mut after = package(&part.bytes);
    let main = String::from_utf8(after.remove("word/document.xml").unwrap()).unwrap();
    assert!(main.contains("descr=\"Tiny sample\""));
    let mut before = package(IMAGE_SOURCE);
    before.remove("word/document.xml");
    assert_eq!(before, after);
}

#[test]
fn revision_disposition_rebinds_each_private_preview_and_preserves_original() {
    let server = Server::start();
    let original = server.open();
    let selection = server.core("selection", json!({
        "opening": original["opening"], "revision": original["revision"], "sourceSha256": original["sourceSha256"],
        "row": row(&original, "Patch me")["id"], "start": 0, "end": 8, "expectedOld": "Patch me",
    })).json(200);
    let preview = server.core("preview", json!({
        "selection": selection["selection"], "replacement": "Replacement 🌱", "trackedAuthor":"Reviewer",
    })).json(200);
    let reviewed = server.core("accept", json!({
        "opening": original["opening"], "revision": original["revision"], "preview": preview["preview"],
        "outputSha256": preview["outputSha256"],
    })).json(200);
    assert_eq!(reviewed["catalog"]["reviewTools"]["reviewableCount"], 2);
    assert_eq!(
        reviewed["rows"][0]["reviewTools"]["revisions"][0]["author"],
        "Reviewer"
    );
    let single = |model: &Value, command: &str, index: usize| {
        let row = &model["rows"][0];
        format(
            model,
            row["text"].as_str().unwrap(),
            0,
            0,
            "reviewTools",
            json!({"command": command, "target": row["reviewTools"]["revisions"][index]["target"]}),
        )
    };
    let accepted = server
        .core("format", single(&reviewed, "accept", 1))
        .json(200);
    assert_eq!(accepted["catalog"]["reviewTools"]["reviewableCount"], 1);
    server
        .core("format", single(&reviewed, "accept", 0))
        .json(409);
    let undo = server.core("undo", key(&accepted)).json(200);
    let reverted = server
        .core(
            "format",
            format(
                &undo,
                undo["rows"][0]["text"].as_str().unwrap(),
                0,
                0,
                "reviewTools",
                json!({"command":"rejectAll"}),
            ),
        )
        .json(200);
    assert_eq!(reverted["catalog"]["reviewTools"]["reviewableCount"], 0);
    assert_eq!(reverted["rows"][0]["text"], "Patch me");
    assert_eq!(
        server
            .download("GET", &reverted["opening"], &reverted["originalRevision"])
            .bytes,
        SOURCE
    );
}

#[test]
#[ignore = "requires Node and real LanguageTool via ROCX_TEST_LANGUAGETOOL_URL"]
fn configured_bridge_preserves_example_mode_and_utf16_offsets() {
    const TOKEN: &str = "fixture-token-for-http-test-only-123456789";
    let language_url =
        std::env::var("ROCX_TEST_LANGUAGETOOL_URL").expect("real LanguageTool origin");
    let entry = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/serve-editor-services.mjs");
    let mut child = Command::new("node")
        .arg(entry)
        .arg("--port")
        .arg("0")
        .env_remove("ROCX_AI_BASE_URL")
        .env_remove("ROCX_AI_MODEL")
        .env_remove("ROCX_AI_API_KEY")
        .env("ROCX_LANGUAGETOOL_URL", language_url)
        .env("ROCX_EDITOR_SERVICES_TOKEN", TOKEN)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut startup = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut startup)
        .unwrap();
    let url = startup
        .trim()
        .strip_prefix("Editor services listening at ")
        .unwrap();
    let bridge = Server {
        address: url.to_owned(),
        child,
    };
    let server = Server::with_config(&[
        ("ROCX_EDITOR_SERVICES_URL", url),
        ("ROCX_EDITOR_SERVICES_TOKEN", TOKEN),
    ]);
    assert_eq!(
        server
            .request("GET", "/api/rewrite/status", "", b"")
            .json(200),
        json!({"mode":"example"})
    );
    assert_eq!(
        server
            .request(
                "POST",
                "/api/rewrite",
                "application/json",
                br#"{"text":"Use it in order to learn.","instruction":"Be concise."}"#
            )
            .json(200),
        json!({"mode":"example","replacement":"Use it to learn."}),
    );
    let text = "🌱 This are bad. I recieved a letter.";
    let payload = json!({"text": text, "language": "en-US"}).to_string();
    let check = || {
        server.request(
            "POST",
            "/api/language/check",
            "application/json",
            payload.as_bytes(),
        )
    };
    let result = check().json(200);
    assert_eq!(result["language"], "en-US");
    let units: Vec<_> = text.encode_utf16().collect();
    assert!(result["matches"].as_array().unwrap().iter().any(|item| {
        let start = item["offset"].as_u64().unwrap() as usize;
        let end = start + item["length"].as_u64().unwrap() as usize;
        String::from_utf16(&units[start..end]).unwrap() == "recieved"
            && item["replacements"]
                .as_array()
                .unwrap()
                .contains(&json!("received"))
    }));
    drop(bridge);
    check().json(503);
    let opened = server.open();
    assert_eq!(
        server
            .download("GET", &opened["opening"], &opened["revision"])
            .bytes,
        SOURCE
    );
}

#[test]
#[ignore = "requires an isolated PostgreSQL 19 database supplied via ROCX_TEST_DATABASE_URL"]
fn postgres_library_replays_receipts_across_restart_and_keeps_exact_bytes() {
    let dsn = std::env::var("ROCX_TEST_DATABASE_URL").expect("dedicated PostgreSQL 19 database");
    let start = || Server::with_config(&[("ROCX_DATABASE_URL", &dsn)]);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let server = start();
    let original = server.open();
    let edited = server
        .core("write", write(&original, "Patch me", "First saved text 🌱"))
        .json(200);
    let accepted_bytes = server
        .download("GET", &edited["opening"], &edited["revision"])
        .bytes;
    let save = |model: &Value, name: &str, document: Value, base: Value, suffix: &str| {
        json!({
            "opening": model["opening"], "revision": model["revision"], "sourceSha256": model["sourceSha256"],
            "name": name, "document": document, "base": base, "requestId": format!("http-{nonce}-{suffix}"),
        })
    };
    let first_request = save(&edited, "First", Value::Null, Value::Null, "first");
    let first = server.library("save", first_request.clone()).json(200);
    assert_eq!(first["sha256"], edited["sourceSha256"]);
    assert_eq!(server.library("save", first_request).json(200), first);
    let second_model = server
        .core("write", write(&edited, "First saved text 🌱", "Second"))
        .json(200);
    let second = server
        .library(
            "save",
            save(
                &second_model,
                "Second",
                first["document"].clone(),
                first["revision"].clone(),
                "second",
            ),
        )
        .json(200);
    assert_eq!(second["sha256"], second_model["sourceSha256"]);
    server
        .library(
            "save",
            save(
                &second_model,
                "Conflict",
                first["document"].clone(),
                first["revision"].clone(),
                "stale",
            ),
        )
        .json(409);
    let restore = json!({
        "document": first["document"], "base": second["revision"], "revision": first["revision"],
        "requestId": format!("http-{nonce}-restore"),
    });
    let restored = server.library("restore", restore.clone()).json(200);
    assert_ne!(restored["revision"], first["revision"]);
    assert_eq!(restored["sha256"], first["sha256"]);
    drop(server);
    let server = start();
    assert_eq!(server.library("restore", restore).json(200), restored);
    let history = server
        .library("history", json!({"document": first["document"]}))
        .json(200);
    assert_eq!(history["revisions"], json!([restored, second, first]));
    let list = server.library("list", json!({})).json(200);
    assert!(list["documents"].as_array().unwrap().contains(&restored));
    let reopened = server
        .library("open", json!({"document": first["document"]}))
        .json(200);
    assert_eq!(reopened["saved"], restored);
    let model = &reopened["model"];
    assert_ne!(model["opening"], edited["opening"]);
    assert_eq!(
        server
            .download("GET", &model["opening"], &model["revision"])
            .bytes,
        accepted_bytes
    );
    assert_eq!(
        server
            .download("GET", &model["opening"], &model["originalRevision"])
            .bytes,
        SOURCE
    );
}
