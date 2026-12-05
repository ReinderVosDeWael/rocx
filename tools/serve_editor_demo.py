"""Serve the local plain-paragraph editor and its DOCX import/export API.

Run after the editor's Vite build; only javascript/editor-demo/dist is served.

GET /api/sample returns a {title, paragraphs} JSON model. POST /api/export
accepts that model as JSON and builds a new DOCX, not a preserved copy.

POST /api/open imports main-body text from DOCX, including paragraphs in
table cells. Styles, other stories and objects are not exported.

GET /api/rewrite/status describes the rewrite mode without contacting a model.
POST /api/rewrite proposes a replacement for explicitly submitted text only.

POST /api/language/check forwards the selected language and submitted text to
the operator-configured LanguageTool service. Only the editor server contacts
that service; its runtime and dictionaries are not served as web assets.

/api/core optionally exposes immutable openings, reviewed replacement,
formatting, undo, history, restore, and revision-exact downloads through the
native editor.

POST /api/library/{list,history,save,restore,open} uses the configured PostgreSQL document library.
Library metadata never includes package bytes; those are available via the
native download route with a fresh opening and revision handle.
"""

import argparse
import json
import mimetypes
import os
import posixpath
import re
import sys
from functools import partial
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from importlib import import_module
from io import BytesIO
from pathlib import Path
from urllib.parse import parse_qsl, unquote
from zipfile import BadZipFile, ZIP_DEFLATED, ZIP_STORED, ZipFile
from zlib import error as ZlibError

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Inches, Pt, RGBColor
from lxml import etree  # installed by python-docx

if __package__:
    from . import editor_rewrite
    from . import language_client
else:
    import editor_rewrite
    import language_client


ASSETS = Path(__file__).resolve().parents[1] / "javascript/editor-demo/dist"
ASSET_TYPES = {
    ".css": "text/css; charset=utf-8",
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".mjs": "text/javascript; charset=utf-8",
    ".json": "application/json",
    ".map": "application/json",
    ".svg": "image/svg+xml",
    ".wasm": "application/wasm",
    ".woff2": "font/woff2",
}
DOCX_TYPE = "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
MAIN_PART = "word/document.xml"
MAX_JSON = 256 * 1024
MAX_DOCX = 2 * 1024 * 1024
MAX_EXPANDED = 4 * 1024 * 1024
MAX_PARAGRAPHS = 2000
MAX_CORE_QUERY = 2048
CORE_JSON_ACTIONS = {
    "/api/core/selection": "selection",
    "/api/core/preview": "preview",
    "/api/core/accept": "accept",
    "/api/core/write": "write",
    "/api/core/format": "format",
    "/api/core/undo": "undo",
    "/api/core/history": "history",
    "/api/core/restore": "restore",
}
LIBRARY_PATHS = {f"/api/library/{action}" for action in ("list", "history", "save", "restore", "open")}
LIBRARY_UNAVAILABLE = "The document library is unavailable. Download your DOCX to keep your changes."
SAMPLE = {
    "title": "A Seed Library for Maple Branch",
    "paragraphs": [
        "We propose a free seed library at Maple Branch, starting with a six-week "
        "spring pilot. Visitors can take up to three packets without a library card.",
        "The garden club will donate 120 packets of beans, lettuce, and native flowers. "
        "Library volunteers will label each packet with sowing dates and instructions.",
        "We request $180 for a countertop organizer, packet envelopes, and large-print "
        "planting cards. The display will sit beside the checkout desk.",
        "At the end of the pilot, staff will count packets taken and collect brief "
        "visitor feedback before deciding whether to run a fall session.",
    ],
}


def demo_document():
    document = Document()
    section = document.sections[0]
    section.page_width, section.page_height = Inches(8.5), Inches(11)
    section.top_margin = section.bottom_margin = Inches(0.9)
    section.left_margin = section.right_margin = Inches(1)
    body = document.styles["Normal"]
    body.font.name = "Calibri"
    body.font.size = Pt(12)
    body.paragraph_format.line_spacing = 1.18
    body.paragraph_format.space_after = Pt(9)
    title = document.styles["Title"]
    title.font.name = "Calibri"
    title.font.size = Pt(28)
    title.font.color.rgb = RGBColor.from_string("244649")
    title.paragraph_format.space_after = Pt(20)
    title.paragraph_format.keep_with_next = True
    return document


def document_bytes(document):
    output = BytesIO()
    document.save(output)
    return output.getvalue()


def export_docx(model):
    document = demo_document()
    document.add_paragraph(model["title"], style="Title")
    for paragraph in model["paragraphs"]:
        document.add_paragraph(paragraph)
    return document_bytes(document)


def validate_model(model):
    if not isinstance(model, dict) or model.keys() != {"title", "paragraphs"}:
        raise ValueError("Expected an object with title and paragraphs.")
    title, paragraphs = model["title"], model["paragraphs"]
    if not isinstance(title, str) or not isinstance(paragraphs, list):
        raise ValueError("Expected a title string and an array of paragraph strings.")
    if len(paragraphs) > MAX_PARAGRAPHS:
        raise ValueError(f"At most {MAX_PARAGRAPHS} paragraphs are supported.")
    for text in (title, *paragraphs):
        if not isinstance(text, str) or editor_rewrite.INVALID_XML.search(text):
            raise ValueError("Title and paragraphs must contain only valid DOCX text.")
    return {
        "title": normalize_breaks(title),
        "paragraphs": [normalize_breaks(text) for text in paragraphs],
    }


def normalize_breaks(text):
    return text.replace("\r\n", "\n").replace("\r", "\n")


def parse_xml(data):
    parser = etree.XMLParser(resolve_entities=False, load_dtd=False, no_network=True)
    root = etree.fromstring(data, parser)
    if root.getroottree().docinfo.doctype:
        raise ValueError("DOCX XML must not contain a document type declaration.")
    return root


def open_docx(data):
    try:
        with ZipFile(BytesIO(data)) as archive:
            members = archive.infolist()
            names = set(archive.namelist())
            if (
                len(names) != len(members)
                or sum(entry.file_size for entry in members) > MAX_EXPANDED
                or any(
                    entry.file_size > MAX_DOCX
                    or entry.flag_bits & 1
                    or entry.compress_type not in {ZIP_STORED, ZIP_DEFLATED}
                    for entry in members
                )
            ):
                raise ValueError("DOCX ZIP exceeds limits or uses unsupported ZIP features.")
            rels = parse_xml(archive.read("_rels/.rels"))
            targets = [r.get("Target", "") for r in rels if
                       r.get("Type") == "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"
                       and r.get("TargetMode", "Internal") == "Internal"]
            if len(targets) != 1:
                raise ValueError("No supported Word document body was found.")
            root = parse_xml(archive.read(posixpath.normpath(targets[0].lstrip("/"))))
    except (KeyError, BadZipFile, EOFError, OSError, RuntimeError, ZlibError, etree.XMLSyntaxError) as exc:
        raise ValueError("Invalid DOCX package.") from exc

    body = root.find(qn("w:body"))
    if root.tag != qn("w:document") or body is None:
        raise ValueError("No supported Word document body was found.")
    ns = {"w": qn("w:body")[1:].split("}")[0]}
    title = ""
    paragraphs = []
    for index, paragraph in enumerate(body.xpath(".//w:p[not(ancestor::w:p or ancestor::w:del)]", namespaces=ns)):
        parts = paragraph.xpath(".//*[self::w:t or self::w:br or self::w:cr or self::w:tab]"
                                "[not(ancestor::w:del or ancestor::w:drawing or ancestor::w:pict)]", namespaces=ns)
        text = "".join((node.text or "") if node.tag == qn("w:t") else
                       "\t" if node.tag == qn("w:tab") else "\n" for node in parts)
        if index == 0 and paragraph.find("w:pPr/w:pStyle[@w:val='Title']", ns) is not None:
            title = text
        else:
            paragraphs.append(text)
    model = validate_model({"title": title, "paragraphs": paragraphs})
    if len(json.dumps(model, ensure_ascii=False, separators=(",", ":")).encode("utf-8")) > MAX_JSON:
        raise ValueError("DOCX text exceeds the editor size limit.")
    return model


class RequestError(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status


def load_core_edits():
    try:
        # Probe the public binding: the adapter can itself import without it.
        import_module("rocx.editor")
        name = ".webapp_core_edits" if __package__ else "webapp_core_edits"
        native = import_module(name, __package__)
        try:
            return native.CoreEdits(), native.CoreEditError
        except native.CoreEditError as exc:
            if exc.status != HTTPStatus.SERVICE_UNAVAILABLE:
                raise
    except ImportError:
        pass  # The plain editor does not require the native package.
    return None, RequestError


def core_json(data):
    def unique_object(pairs):
        result = dict(pairs)
        if len(result) != len(pairs):
            raise ValueError
        return result

    def reject_constant(_):
        raise ValueError

    try:
        payload = json.loads(data.decode("utf-8"), object_pairs_hook=unique_object, parse_constant=reject_constant)
    except (ValueError, RecursionError):
        raise RequestError(HTTPStatus.BAD_REQUEST, "Expected valid UTF-8 JSON with unique fields.") from None
    if not isinstance(payload, dict):
        raise RequestError(HTTPStatus.BAD_REQUEST, "Expected a JSON object.")
    return payload


def core_download_query(query):
    try:
        if len(query) > MAX_CORE_QUERY or not query.isascii() or re.search(r"%(?![0-9A-Fa-f]{2})", query):
            raise ValueError
        pairs = parse_qsl(query, keep_blank_values=True, strict_parsing=True, max_num_fields=2, errors="strict")
        params = dict(pairs)
        if params.keys() != {"opening", "revision"} or any(not value.strip() for value in params.values()):
            raise ValueError
    except ValueError:
        raise RequestError(HTTPStatus.BAD_REQUEST, "Expected exactly one opening and one revision.") from None
    return params["opening"], params["revision"]


class Handler(BaseHTTPRequestHandler):
    def __init__(self, *args, assets, sample, rewrite_service, core_edits, core_error,
                 library, library_error):
        self.assets, self.sample, self.rewrite_service = assets, sample, rewrite_service
        self.core_edits, self.core_error = core_edits, core_error
        self.library, self.library_error = library, library_error
        super().__init__(*args)

    def setup(self):
        self.request.settimeout(10)
        super().setup()

    def log_message(self, format, *args):
        # BaseHTTPRequestHandler can log raw request URLs and malformed input.
        pass

    def reply(self, status, content_type, data, *, download=False, no_store=False, allow=None):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("X-Content-Type-Options", "nosniff")
        if no_store:
            self.send_header("Cache-Control", "no-store")
        if download:
            self.send_header("Content-Disposition", 'attachment; filename="proposal.docx"')
        if allow:
            self.send_header("Allow", allow)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    def json_reply(self, status, data, *, allow=None):
        self.reply(status, "application/json; charset=utf-8", json.dumps(data).encode("utf-8"),
                   no_store=True, allow=allow)

    def do_HEAD(self):
        self.do_GET()

    def send_error(self, code, message=None, explain=None):
        # The base class otherwise sends HTML for methods it cannot dispatch.
        if code == HTTPStatus.NOT_IMPLEMENTED and self.path.partition("?")[0].startswith("/api/library/"):
            self.handle_library()
        else:
            super().send_error(code, message, explain)

    def do_GET(self):
        path = self.path.partition("?")[0]
        if path.startswith("/api/library/"):
            self.handle_library()
            return
        if path.startswith("/api/core/"):
            self.handle_core()
            return
        if path == "/api/sample":
            self.json_reply(HTTPStatus.OK, self.sample)
            return
        if path == "/api/rewrite/status":
            try:
                self.require_local_origin()
            except RequestError as exc:
                self.json_reply(exc.status, {"error": str(exc)})
            else:
                self.json_reply(HTTPStatus.OK, {"mode": self.rewrite_service.mode})
            return
        try:
            path = unquote(path, errors="strict")
            if not path.startswith("/") or any(part in {".", ".."} for part in path.split("/")):
                raise ValueError("Invalid asset path.")
            asset = (self.assets / (path.lstrip("/") or "index.html")).resolve()
            if not asset.is_relative_to(self.assets) or not asset.is_file():
                raise ValueError("Not a demo asset.")
            data = asset.read_bytes()
        except (OSError, RuntimeError, ValueError):
            self.json_reply(HTTPStatus.NOT_FOUND, {"error": "Not found."})
        else:
            mime = ASSET_TYPES.get(asset.suffix.lower())
            if mime is None:
                mime = mimetypes.guess_type(asset.name)[0] or "application/octet-stream"
            self.reply(HTTPStatus.OK, mime, data)

    def read_body(self, max_size):
        lengths = self.headers.get_all("Content-Length", [])
        if self.headers.get_all("Transfer-Encoding") or len(lengths) != 1:
            raise RequestError(HTTPStatus.BAD_REQUEST, "Expected one Content-Length and no transfer encoding.")
        length = lengths[0].strip()
        if not re.fullmatch(r"[0-9]+", length):
            raise RequestError(HTTPStatus.BAD_REQUEST, "Invalid Content-Length.")
        length = length.lstrip("0") or "0"
        if len(length) > len(str(max_size)) or int(length) > max_size:
            raise RequestError(HTTPStatus.REQUEST_ENTITY_TOO_LARGE, "Request body exceeds the size limit.")
        size = int(length)
        try:
            body = self.rfile.read(size)
        except TimeoutError as exc:
            raise RequestError(HTTPStatus.REQUEST_TIMEOUT, "Timed out reading request body.") from exc
        if len(body) != size:
            raise RequestError(HTTPStatus.BAD_REQUEST, "Incomplete request body.")
        return body

    def require_local_origin(self):
        host, port = self.server.server_address
        authority = f"{host}:{port}"
        origin = f"http://{host if port == 80 else authority}"
        hosts = ([authority], [host]) if port == 80 else ([authority],)
        if (
            self.headers.get_all("Host", []) not in hosts
            or self.headers.get_all("Origin", []) not in ([], [origin])
            or self.headers.get_all("Sec-Fetch-Site", []) not in ([], ["same-origin"], ["none"])
        ):
            raise RequestError(HTTPStatus.FORBIDDEN, "Only the local editor origin can access this API.")

    def require_content_type(self, media_type):
        if len(self.headers.get_all("Content-Type", [])) != 1 or self.headers.get_content_type() != media_type:
            raise RequestError(HTTPStatus.UNSUPPORTED_MEDIA_TYPE, f"Expected {media_type}.")

    def handle_core(self):
        path, separator, query = self.path.partition("?")
        try:
            self.require_local_origin()
            if path == "/api/core/download":
                allowed = ("GET", "HEAD")
            elif path == "/api/core/open" or path in CORE_JSON_ACTIONS:
                allowed = ("POST",)
            else:
                raise RequestError(HTTPStatus.NOT_FOUND, "Not found.")
            if self.command not in allowed:
                self.json_reply(HTTPStatus.METHOD_NOT_ALLOWED, {"error": "Method not allowed."},
                                allow=", ".join(allowed))
                return
            if self.core_edits is None:
                raise RequestError(HTTPStatus.SERVICE_UNAVAILABLE, "Native DOCX editing is unavailable.")
            if path == "/api/core/download":
                opening, revision = core_download_query(query)
                data = self.core_edits.download(opening, revision)
                self.reply(HTTPStatus.OK, DOCX_TYPE, data, download=True, no_store=True)
            elif separator:
                raise RequestError(HTTPStatus.BAD_REQUEST, "POST endpoints do not accept a query string.")
            elif path == "/api/core/open":
                self.require_content_type(DOCX_TYPE)
                result = self.core_edits.open(self.read_body(MAX_DOCX))
                self.json_reply(HTTPStatus.OK, result)
            else:
                self.require_content_type("application/json")
                payload = core_json(self.read_body(MAX_JSON))
                result = getattr(self.core_edits, CORE_JSON_ACTIONS[path])(payload)
                self.json_reply(HTTPStatus.OK, result)
        except (RequestError, self.core_error) as exc:
            self.json_reply(exc.status, {"error": str(exc)})

    def handle_library(self):
        path, separator, _ = self.path.partition("?")
        try:
            self.require_local_origin()
            if path not in LIBRARY_PATHS:
                raise RequestError(HTTPStatus.NOT_FOUND, "Not found.")
            if self.command != "POST":
                self.json_reply(HTTPStatus.METHOD_NOT_ALLOWED, {"error": "Method not allowed."}, allow="POST")
                return
            if separator:
                raise RequestError(HTTPStatus.BAD_REQUEST, "POST endpoints do not accept a query string.")
            self.require_content_type("application/json")
            if self.headers.get_content_charset("utf-8") != "utf-8":
                raise RequestError(HTTPStatus.UNSUPPORTED_MEDIA_TYPE, "Expected UTF-8 JSON.")
            payload = core_json(self.read_body(MAX_JSON))
            if self.library is None:
                raise RequestError(HTTPStatus.SERVICE_UNAVAILABLE, LIBRARY_UNAVAILABLE)
            if path == "/api/library/list":
                if payload:
                    raise RequestError(HTTPStatus.BAD_REQUEST, "Expected an empty JSON object.")
                result = self.library.recent()
            elif path == "/api/library/history":
                if payload.keys() != {"document"}:
                    raise RequestError(HTTPStatus.BAD_REQUEST, "Expected document.")
                result = self.library.history(payload["document"])
            elif path == "/api/library/restore":
                if payload.keys() != {"document", "base", "revision", "requestId"}:
                    raise RequestError(HTTPStatus.BAD_REQUEST, "Expected document, base, revision and requestId.")
                result = self.library.restore(
                    document=payload["document"], base=payload["base"],
                    revision=payload["revision"], request_id=payload["requestId"],
                )
            elif self.core_edits is None:
                raise RequestError(HTTPStatus.SERVICE_UNAVAILABLE, "Native DOCX editing is unavailable.")
            elif path == "/api/library/save":
                result = self.core_edits.save_to_library(self.library, payload)
            else:
                result = self.core_edits.open_from_library(self.library, payload)
        except (RequestError, self.core_error) as exc:
            self.json_reply(exc.status, {"error": str(exc)})
        except self.library_error as exc:
            message = LIBRARY_UNAVAILABLE if exc.status >= 500 else str(exc)
            self.json_reply(exc.status, {"error": message})
        except OSError:
            self.json_reply(HTTPStatus.SERVICE_UNAVAILABLE, {"error": LIBRARY_UNAVAILABLE})
        else:
            self.json_reply(HTTPStatus.OK, result)

    def post_rewrite(self):
        self.require_local_origin()
        self.require_content_type("application/json")
        data = editor_rewrite.parse_request(self.read_body(editor_rewrite.MAX_BODY))
        try:
            replacement = self.rewrite_service.rewrite(data)
        except editor_rewrite.ProviderTimeout:
            raise RequestError(HTTPStatus.GATEWAY_TIMEOUT, "The rewrite provider timed out.") from None
        except editor_rewrite.ProviderError:
            raise RequestError(HTTPStatus.BAD_GATEWAY, "The rewrite provider could not return a suggestion.") from None
        self.json_reply(HTTPStatus.OK, {"mode": self.rewrite_service.mode, "replacement": replacement})

    def do_POST(self):
        path = self.path.partition("?")[0]
        if path.startswith("/api/library/"):
            self.handle_library()
            return
        if path.startswith("/api/core/"):
            self.handle_core()
            return
        try:
            if path == "/api/language/check":
                self.require_local_origin()
                self.require_content_type("application/json")
                if "?" in self.path:
                    raise RequestError(400, "POST endpoints do not accept a query string.")
                payload = core_json(self.read_body(MAX_JSON))
                if payload.keys() != {"text", "language"}:
                    raise RequestError(400, "Expected text and language.")
                text, language = payload["text"], payload["language"]
                if isinstance(text, str) and editor_rewrite.INVALID_XML.search(text):
                    raise RequestError(400, "Expected nonblank document text.")
                try:
                    result = language_client.check(text, language)
                except language_client.TextTooLong:
                    raise RequestError(413, f"Check a shorter passage ({language_client.MAX_TEXT:,} UTF-16 units per request).") from None
                except language_client.LanguageToolUnavailable as exc:
                    raise RequestError(503, str(exc)) from None
                self.json_reply(200, result)
            elif path == "/api/export":
                if self.headers.get_content_type() != "application/json":
                    raise RequestError(HTTPStatus.UNSUPPORTED_MEDIA_TYPE, "Expected application/json.")
                data = self.read_body(MAX_JSON)
                try:
                    model = json.loads(data.decode("utf-8"))
                except (ValueError, RecursionError) as exc:
                    raise ValueError("Expected valid UTF-8 JSON.") from exc
                self.reply(HTTPStatus.OK, DOCX_TYPE, export_docx(validate_model(model)), download=True)
            elif path == "/api/open":
                self.json_reply(HTTPStatus.OK, open_docx(self.read_body(MAX_DOCX)))
            elif path == "/api/rewrite":
                self.post_rewrite()
            else:
                raise RequestError(HTTPStatus.NOT_FOUND, "Not found.")
        except RequestError as exc:
            self.json_reply(exc.status, {"error": str(exc)})
        except ValueError as exc:
            self.json_reply(HTTPStatus.BAD_REQUEST, {"error": str(exc)})


def load_library(dsn):
    if not dsn or not dsn.strip():
        return None, RequestError
    try:
        name = ".webapp_library" if __package__ else "webapp_library"
        storage = import_module(name, __package__)
    except ImportError:
        print("Document library unavailable: install the PostgreSQL driver with "
              "'uv sync --locked --extra interop --extra library', or run "
              "\"python -m pip install 'psycopg[binary]'\" in the Python environment running the editor "
              "(install 'psycopg' with system libpq if no wheel is available).",
              file=sys.stderr)
    else:
        try:
            return storage.Library(dsn), storage.LibraryError
        except (storage.LibraryError, OSError, ValueError):
            print("Document library unavailable: check the PostgreSQL service and "
                  "ROCX_DATABASE_URL. Editing and downloads remain available.", file=sys.stderr)
    return None, RequestError


def make_server(port, *, library_dsn=None):
    rewrite_service = editor_rewrite.RewriteService.from_env(os.environ)
    core_edits, core_error = load_core_edits()
    sample = open_docx(export_docx(SAMPLE))
    assets = ASSETS.resolve()
    library, library_error = load_library(library_dsn)
    handler = partial(Handler, assets=assets, sample=sample, rewrite_service=rewrite_service,
                      core_edits=core_edits, core_error=core_error, library=library, library_error=library_error)
    return ThreadingHTTPServer(("127.0.0.1", port), handler)


def main():
    parser = argparse.ArgumentParser(
        description="Serve the local DOCX editor demo.",
        epilog="Set ROCX_DATABASE_URL to enable PostgreSQL saves. Without it, edit and download only.",
    )
    parser.add_argument("--port", type=int, default=8000, help="HTTP port (default: 8000)")
    args = parser.parse_args()
    if not 0 <= args.port <= 65535:
        parser.error("--port must be between 0 and 65535")
    try:
        server = make_server(args.port, library_dsn=os.environ.get("ROCX_DATABASE_URL") or None)
    except (editor_rewrite.ConfigurationError, RequestError) as exc:
        parser.error(str(exc))
    with server:
        print(f"Open http://127.0.0.1:{server.server_port}/ (Ctrl-C to stop)", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
