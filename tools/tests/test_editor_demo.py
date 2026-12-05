"""Exercise the editor demo over loopback, with independent DOCX readback."""

import json
import unittest
from http.client import HTTPConnection
from io import BytesIO
from threading import Thread
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile

from docx import Document

from tools import serve_editor_demo as demo


class EditorDemoTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # Test HTTP handling without requiring npm. Use the real build if present.
        cls.assets = demo.ASSETS
        if not (cls.assets / "index.html").is_file():
            cls.assets = cls.assets.parents[1] / "experimental-layout/demo"
        with patch.object(demo, "ASSETS", cls.assets):
            cls.server = demo.make_server(0)
        cls.addClassCleanup(cls.server.server_close)
        thread = Thread(target=cls.server.serve_forever, daemon=True)
        thread.start()
        cls.addClassCleanup(thread.join)
        cls.addClassCleanup(cls.server.shutdown)

    def request(self, method, path, body=None, headers=None, *, port=None):
        connection = HTTPConnection("127.0.0.1", port or self.server.server_port, timeout=5)
        try:
            connection.request(method, path, body=body, headers=headers or {})
            response = connection.getresponse()
            return response.status, response.headers, response.read()
        finally:
            connection.close()

    def export(self, model):
        return self.request(
            "POST", "/api/export", json.dumps(model).encode(), {"Content-Type": "application/json"}
        )

    def test_loopback_static_files_and_sample(self):
        self.assertEqual("127.0.0.1", self.server.server_address[0])
        status, headers, data = self.request("GET", "/")
        self.assertEqual(200, status)
        self.assertEqual("text/html", headers.get_content_type())
        self.assertEqual((self.assets / "index.html").read_bytes(), data)
        script = next(self.assets.rglob("*.js"), None) or next(self.assets.rglob("*.mjs"))
        status, headers, data = self.request("GET", "/" + script.relative_to(self.assets).as_posix())
        self.assertEqual(200, status)
        self.assertEqual("text/javascript", headers.get_content_type())
        self.assertEqual(script.read_bytes(), data)
        for path in ("/missing", "/%2e%2e/README.md", "/%00"):
            with self.subTest(path=path):
                self.assertEqual(404, self.request("GET", path)[0])

        status, headers, data = self.request("GET", "/api/sample")
        self.assertEqual(200, status)
        self.assertEqual("application/json", headers.get_content_type())
        model = json.loads(data)
        self.assertEqual("A Seed Library for Maple Branch", model["title"])
        self.assertGreaterEqual(len(model["paragraphs"]), 3)
        self.assertTrue(all(isinstance(paragraph, str) and paragraph for paragraph in model["paragraphs"]))

    def test_nested_assets_are_served_without_directory_listings(self):
        root = demo.ASSETS.parents[1] / "experimental-layout"
        with patch.object(demo, "ASSETS", root), demo.make_server(0) as server:
            thread = Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                with self.subTest(path="/demo/main.mjs"):
                    status, headers, data = self.request("GET", "/demo/main.mjs?v=1", port=server.server_port)
                    self.assertEqual(200, status)
                    self.assertEqual("text/javascript", headers.get_content_type())
                    self.assertEqual((root / "demo/main.mjs").read_bytes(), data)
                self.assertEqual(404, self.request("GET", "/demo/", port=server.server_port)[0])
            finally:
                server.shutdown()
                thread.join()

    def test_export_is_docx_and_open_round_trips(self):
        model = {
            "title": "Seed swap — revised",
            "paragraphs": ["", "  Café & <seeds> 🌱\tnotes\nNew line", " ", ""],
        }
        status, headers, data = self.export(model)
        self.assertEqual(200, status)
        self.assertEqual(demo.DOCX_TYPE, headers.get_content_type())
        self.assertEqual('attachment; filename="proposal.docx"', headers["Content-Disposition"])
        document = Document(BytesIO(data))
        self.assertEqual([model["title"], *model["paragraphs"]], [p.text for p in document.paragraphs])
        self.assertEqual("Title", document.paragraphs[0].style.name)
        self.assertEqual(0.9, document.sections[0].top_margin.inches)
        status, _, data = self.request("POST", "/api/open", data)
        self.assertEqual(200, status)
        self.assertEqual(model, json.loads(data))

    def test_open_accepts_plain_stock_template_without_title(self):
        document = Document()
        document.add_paragraph("This remains a body paragraph.")
        document.add_paragraph()
        data = BytesIO()
        document.save(data)
        status, _, response = self.request("POST", "/api/open", data.getvalue())
        self.assertEqual(200, status)
        self.assertEqual(
            {"title": "", "paragraphs": ["This remains a body paragraph.", ""]},
            json.loads(response),
        )

    def test_export_rejects_bad_inputs(self):
        for model in (
            {"title": "", "paragraphs": [{}]},
            {"title": "", "paragraphs": ["\0"]},
            {"title": "\ud800", "paragraphs": []},
            {"title": "", "paragraphs": [], "path": "proposal.docx"},
            {"title": "", "paragraphs": [""] * (demo.MAX_PARAGRAPHS + 1)},
        ):
            with self.subTest(model=str(model)[:100]):
                status, _, data = self.export(model)
                self.assertEqual(400, status)
                self.assertTrue(json.loads(data)["error"])
        headers = {"Content-Type": "application/json"}
        self.assertEqual(400, self.request("POST", "/api/export", b"{", headers)[0])
        self.assertEqual(413, self.request("POST", "/api/export", b" " * (demo.MAX_JSON + 1), headers)[0])

    def test_open_rejects_unsupported_structures_and_formatting(self):
        changes = {
            "bold": lambda doc: setattr(doc.add_paragraph().add_run("Bold"), "bold", True),
            "table": lambda doc: doc.add_table(rows=1, cols=1),
            "heading": lambda doc: doc.add_heading("Heading", level=1),
            "page break": lambda doc: doc.add_page_break(),
            "header": lambda doc: setattr(doc.sections[0].header.paragraphs[0], "text", "Header"),
        }
        for name, change in changes.items():
            with self.subTest(name=name):
                document = Document()
                change(document)
                archive = BytesIO()
                document.save(archive)
                status, _, data = self.request("POST", "/api/open", archive.getvalue())
                self.assertEqual(400, status)
                self.assertTrue(json.loads(data)["error"])

    def test_open_rejects_bad_zip_and_excessive_expanded_size(self):
        self.assertEqual(400, self.request("POST", "/api/open", b"not an archive")[0])
        archive = BytesIO()
        with ZipFile(archive, "w", compression=ZIP_DEFLATED) as package:
            for index in range(3):
                package.writestr(f"part-{index}", b" " * demo.MAX_DOCX)
        self.assertLess(len(archive.getbuffer()), demo.MAX_DOCX)
        status, _, response = self.request("POST", "/api/open", archive.getvalue())
        self.assertEqual(400, status)
        self.assertIn("ZIP exceeds limits", json.loads(response)["error"])


if __name__ == "__main__":
    unittest.main()
