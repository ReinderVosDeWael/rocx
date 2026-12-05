"""Serve the local plain-paragraph editor and its DOCX import/export API.

Run after the editor's Vite build; only javascript/editor-demo/dist is served.

GET /api/sample returns a {title, paragraphs} JSON model. POST /api/export
accepts that model as JSON and builds a new DOCX, not a preserved copy.

POST /api/open accepts raw DOCX bytes. It recognizes this demo's exports and
plain documents using the installed python-docx default template. A leading
Title paragraph is optional; all other paragraphs must use Normal, with no
direct formatting. Text, tabs, line breaks, and empty paragraphs survive.
Other package parts (including metadata) must match a supported template.
Files resaved by Word or Writer may no longer match even if visually plain.
"""

import argparse
import json
import mimetypes
import re
from functools import partial
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
from pathlib import Path
from urllib.parse import unquote
from zipfile import BadZipFile, ZIP_DEFLATED, ZIP_STORED, ZipFile
from zlib import error as ZlibError

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Inches, Pt, RGBColor
from lxml import etree  # installed by python-docx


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
INVALID_XML = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\ud800-\udfff\ufffe\uffff]")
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
        if not isinstance(text, str) or INVALID_XML.search(text):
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


def structure(element):
    """Compare known section properties without depending on namespace prefixes."""
    return (
        element.tag,
        dict(element.attrib),
        (element.text or "").strip(),
        tuple((structure(child), (child.tail or "").strip()) for child in element),
    )


def template_profile(document):
    with ZipFile(BytesIO(document_bytes(document))) as archive:
        parts = {name: archive.read(name) for name in archive.namelist() if name != MAIN_PART}
        root = parse_xml(archive.read(MAIN_PART))
        section = root.find(f"{qn('w:body')}/{qn('w:sectPr')}")
    return parts, dict(root.attrib), structure(section)


def container(element, tag, attributes=None):
    return (
        element.tag == qn(tag)
        and element.attrib == (attributes or {})
        and not (element.text or "").strip()
        and all(not (child.tail or "").strip() for child in element)
    )


def read_paragraph(paragraph):
    if not container(paragraph, "w:p"):
        raise ValueError("Only plain body paragraphs are supported.")
    start = 0
    title = False
    if len(paragraph) and paragraph[0].tag == qn("w:pPr"):
        props = paragraph[0]
        if not container(props, "w:pPr") or len(props) != 1:
            raise ValueError("Direct paragraph formatting is not supported.")
        style = props[0].get(qn("w:val"))
        if (
            style not in {"Title", "Normal"}
            or not container(props[0], "w:pStyle", {qn("w:val"): style})
            or len(props[0])
        ):
            raise ValueError("Only Title and Normal paragraph styles are supported.")
        title = style == "Title"
        start = 1

    text = []
    for run in paragraph[start:]:
        if not container(run, "w:r"):
            raise ValueError("Only plain text runs are supported.")
        for inline in run:
            if inline.tag == qn("w:t") and not len(inline) and inline.attrib in (
                {}, {qn("xml:space"): "preserve"}, {qn("xml:space"): "default"}
            ):
                text.append(inline.text or "")
            elif not len(inline) and container(inline, "w:tab"):
                text.append("\t")
            elif not len(inline) and container(inline, "w:br"):
                text.append("\n")
            else:
                raise ValueError("Only text, tabs and line breaks are supported in runs.")
    return title, "".join(text)


def open_docx(data, profiles):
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
            candidates = [profile for profile in profiles if names == profile[0].keys() | {MAIN_PART}]
            if not candidates:
                raise ValueError("DOCX contains unsupported package parts.")
            parts = {name: archive.read(name) for name in names if name != MAIN_PART}
            layouts = [(attrs, section) for expected, attrs, section in candidates if parts == expected]
            if not layouts:
                raise ValueError("DOCX package differs from the supported templates.")
            root = parse_xml(archive.read(MAIN_PART))
    except (BadZipFile, EOFError, OSError, RuntimeError, ZlibError, etree.XMLSyntaxError) as exc:
        raise ValueError("Invalid DOCX package.") from exc

    sections = [section for attrs, section in layouts if container(root, "w:document", attrs)]
    if not sections or len(root) != 1 or not container(root[0], "w:body"):
        raise ValueError("Only the main document body is supported.")
    body = root[0]
    if not len(body) or body[-1].tag != qn("w:sectPr") or structure(body[-1]) not in sections:
        raise ValueError("DOCX uses unsupported section properties.")
    if len(body) > MAX_PARAGRAPHS + 2:
        raise ValueError(f"At most {MAX_PARAGRAPHS} paragraphs are supported.")

    title = ""
    paragraphs = []
    for index, paragraph in enumerate(list(body)[:-1]):
        is_title, text = read_paragraph(paragraph)
        if is_title:
            if index != 0:
                raise ValueError("Title must be the first paragraph.")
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


class Handler(BaseHTTPRequestHandler):
    def __init__(self, *args, assets, sample, profiles):
        self.assets, self.sample, self.profiles = assets, sample, profiles
        super().__init__(*args)

    def setup(self):
        self.request.settimeout(10)
        super().setup()

    def reply(self, status, content_type, data, *, download=False):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("X-Content-Type-Options", "nosniff")
        if download:
            self.send_header("Content-Disposition", 'attachment; filename="proposal.docx"')
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    def json_reply(self, status, data):
        self.reply(status, "application/json; charset=utf-8", json.dumps(data).encode("utf-8"))

    def do_HEAD(self):
        self.do_GET()

    def do_GET(self):
        path = self.path.partition("?")[0]
        if path == "/api/sample":
            self.json_reply(HTTPStatus.OK, self.sample)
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

    def do_POST(self):
        path = self.path.partition("?")[0]
        try:
            if path == "/api/export":
                if self.headers.get_content_type() != "application/json":
                    raise RequestError(HTTPStatus.UNSUPPORTED_MEDIA_TYPE, "Expected application/json.")
                data = self.read_body(MAX_JSON)
                try:
                    model = json.loads(data.decode("utf-8"))
                except (ValueError, RecursionError) as exc:
                    raise ValueError("Expected valid UTF-8 JSON.") from exc
                self.reply(HTTPStatus.OK, DOCX_TYPE, export_docx(validate_model(model)), download=True)
            elif path == "/api/open":
                self.json_reply(HTTPStatus.OK, open_docx(self.read_body(MAX_DOCX), self.profiles))
            else:
                raise RequestError(HTTPStatus.NOT_FOUND, "Not found.")
        except RequestError as exc:
            self.json_reply(exc.status, {"error": str(exc)})
        except ValueError as exc:
            self.json_reply(HTTPStatus.BAD_REQUEST, {"error": str(exc)})


def make_server(port):
    profiles = (template_profile(demo_document()), template_profile(Document()))
    sample = open_docx(export_docx(SAMPLE), profiles)
    handler = partial(Handler, assets=ASSETS.resolve(), sample=sample, profiles=profiles)
    return ThreadingHTTPServer(("127.0.0.1", port), handler)


def main():
    parser = argparse.ArgumentParser(description="Serve the local DOCX editor demo.")
    parser.add_argument("--port", type=int, default=8000, help="HTTP port (default: 8000)")
    args = parser.parse_args()
    if not 0 <= args.port <= 65535:
        parser.error("--port must be between 0 and 65535")
    with make_server(args.port) as server:
        print(f"Open http://127.0.0.1:{server.server_port}/ (Ctrl-C to stop)", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
