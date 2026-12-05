"""Exercise the in-memory preserving edit bridge with independent DOCX bytes."""

from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from io import BytesIO
import subprocess
import sys
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from docx import Document
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls
from lxml import etree

from tools import webapp_core_edits as core

_MAIN = "word/document.xml"
_NS = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
_ORIGINAL_ROW = "🌱 old bold suffix"


def _fixture():
    doc = Document()
    doc.add_paragraph("Report", style="Title")
    table = doc.add_table(rows=1, cols=3)
    for i, text in enumerate((_ORIGINAL_ROW, "another cell", "last cell")):
        table.cell(0, i).text = text
    doc.add_paragraph(_ORIGINAL_ROW)
    target = doc.add_paragraph("🌱 ")
    target.add_run("old")
    target.add_run(" bold suffix").bold = True
    doc.add_paragraph("old\tprotected")
    control = parse_xml(
        f'<w:sdt {nsdecls("w")}><w:sdtPr/><w:sdtContent>'
        '<w:p><w:r><w:t>Outside the direct body</w:t></w:r></w:p>'
        '</w:sdtContent></w:sdt>'
    )
    doc.element.body.insert_element_before(control, "w:sectPr")
    doc.sections[0].header.paragraphs[0].text = "Keep this header"
    buf = BytesIO()
    doc.save(buf)
    return buf.getvalue()


def _parts(data):
    with ZipFile(BytesIO(data)) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def _address(opening):
    return {key: opening[key] for key in ("opening", "revision")}


def _selection(opening, *, index=3, start=2, end=5, old="old"):
    return {
        **_address(opening),
        "sourceSha256": opening["sourceSha256"],
        "row": opening["rows"][index]["id"],
        "start": start,
        "end": end,
        "expectedOld": old,
    }


def _accept(opening, preview):
    return {**_address(opening), **{key: preview[key] for key in ("preview", "outputSha256")}}


class CoreEditsAvailabilityTests(unittest.TestCase):
    def test_module_imports_without_rocx(self):
        result = subprocess.run(
            [sys.executable, "-B", "-S", "-c", """
import sys
sys.modules['rocx'] = None
from tools.webapp_core_edits import CoreEditError, CoreEdits
try:
    CoreEdits().open(b'data')
except CoreEditError as exc:
    assert exc.status == 503
else:
    raise AssertionError('accepted a package without the native editor')
"""],
            text=True,
            capture_output=True,
            timeout=30,
        )
        self.assertEqual(0, result.returncode, result.stderr)


@unittest.skipIf(core.ImportedDocument is None, "native rocx editor unavailable")
class CoreEditsTests(unittest.TestCase):
    def setUp(self):
        self.source = _fixture()
        self.service = core.CoreEdits()
        self.opening = self.service.open(self.source)

    def assert_status(self, status, method, *args, **kwargs):
        with self.assertRaises(core.CoreEditError) as error:
            method(*args, **kwargs)
        self.assertEqual(status, error.exception.status, error.exception.message)

    def stage(self, replacement="new & 🌿"):
        selection = self.service.selection(_selection(self.opening))
        return self.service.preview({**selection, "replacement": replacement})

    def test_structural_target_and_exact_preserved_download(self):
        rows = self.opening["rows"]
        self.assertEqual(6, len(rows))
        self.assertEqual("Report", rows[0]["text"])
        self.assertFalse(rows[0]["candidate"])
        self.assertEqual("[Table — read-only]", rows[1]["text"])
        self.assertFalse(rows[1]["candidate"])
        self.assertEqual("[Unsupported body block — read-only]", rows[5]["text"])
        self.assertFalse(rows[5]["candidate"])
        self.assertEqual([_ORIGINAL_ROW] * 2, [rows[i]["text"] for i in (2, 3)])
        self.assertNotEqual(rows[2]["id"], rows[3]["id"])
        self.assertEqual(sha256(self.source).hexdigest(), self.opening["sourceSha256"])

        preview = self.stage()
        self.assertEqual(("old", "new & 🌿"), (preview["before"], preview["after"]))
        self.assert_status(404, self.service.download, self.opening["opening"], preview["preview"])
        self.assertEqual(self.source, self.service.download(**_address(self.opening)))
        accepted = self.service.accept(_accept(self.opening, preview))
        edited = self.service.download(**_address(accepted))
        self.assertEqual(preview["outputSha256"], sha256(edited).hexdigest())
        self.assertEqual(preview["outputSha256"], accepted["sourceSha256"])
        self.assertNotEqual(self.opening["revision"], accepted["revision"])
        self.assertNotEqual(rows[3]["id"], accepted["rows"][3]["id"])
        self.assertEqual(self.source, self.service.download(**_address(self.opening)))

        reopened = Document(BytesIO(edited))
        self.assertEqual("Keep this header", reopened.sections[0].header.paragraphs[0].text)
        self.assertEqual(_ORIGINAL_ROW, reopened.tables[0].cell(0, 0).text)
        self.assertEqual(_ORIGINAL_ROW, reopened.paragraphs[1].text)
        self.assertEqual("🌱 new & 🌿 bold suffix", reopened.paragraphs[2].text)
        self.assertTrue(reopened.paragraphs[2].runs[2].bold)

        before, after = _parts(self.source), _parts(edited)
        source_tree = etree.fromstring(before.pop(_MAIN))
        edited_tree = etree.fromstring(after.pop(_MAIN))
        self.assertEqual(before, after)
        source_tree.find("./w:body/w:p[3]/w:r[2]/w:t", _NS).text = "new & 🌿"
        self.assertEqual(
            etree.tostring(source_tree, method="c14n", exclusive=True),
            etree.tostring(edited_tree, method="c14n", exclusive=True),
        )

    def test_rejects_bad_offsets_wrong_targets_and_invalid_replacement(self):
        select = self.service.selection
        for changes in (
            {"start": 3, "end": 6},  # UTF-16 rather than scalar offsets.
            {"start": True},
            {"end": 2},
            {"end": 100},
            {"expectedOld": "bad"},
        ):
            with self.subTest(changes=changes):
                self.assert_status(422, select, {**_selection(self.opening), **changes})
        self.assert_status(409, select, {**_selection(self.opening), "sourceSha256": "0" * 64})
        for index, old in ((0, "Rep"), (1, "[Ta"), (4, "old"), (5, "[Un")):
            with self.subTest(index=index):
                self.assert_status(422, select, _selection(self.opening, index=index, start=0, end=3, old=old))
        selection = select(_selection(self.opening))
        for text in ("new\ttab", "new\u2028line", "\ud800", "x" * (core.MAX_PASSAGE + 1)):
            with self.subTest(text=text[:15]):
                self.assert_status(422, self.service.preview, {**selection, "replacement": text})
        self.assertEqual(self.source, self.service.download(**_address(self.opening)))

    def test_checks_opening_head_and_digest_before_accept(self):
        first = self.stage("first")
        second = self.stage("second")
        twin = self.service.open(self.source)
        self.assertNotEqual(self.opening["opening"], twin["opening"])
        self.assertNotEqual(self.opening["revision"], twin["revision"])
        self.assertEqual(self.opening["sourceSha256"], twin["sourceSha256"])
        self.assert_status(409, self.service.accept, _accept(twin, first))
        self.assert_status(409, self.service.accept, {**_accept(self.opening, first), "outputSha256": "0" * 64})

        def accept(preview):
            try:
                return self.service.accept(_accept(self.opening, preview))
            except core.CoreEditError as error:
                return error.status

        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(accept, (first, second)))
        self.assertEqual(1, results.count(409))
        committed, = (result for result in results if isinstance(result, dict))
        winner = (first, second)[results.index(committed)]
        self.assertEqual(winner["outputSha256"], sha256(self.service.download(**_address(committed))).hexdigest())
        self.assert_status(409, self.service.selection, _selection(self.opening))
        self.assertEqual(self.source, self.service.download(**_address(twin)))

    def test_no_op_keeps_revision_and_exact_original(self):
        preview = self.stage("old")
        self.assertEqual(self.opening["sourceSha256"], preview["outputSha256"])
        self.assertEqual(self.opening, self.service.accept(_accept(self.opening, preview)))
        self.assert_status(409, self.service.accept, _accept(self.opening, preview))
        self.assertEqual(self.source, self.service.download(**_address(self.opening)))

    def test_bounded_openings_and_revision_history(self):
        with patch.object(core, "MAX_OPENINGS", 2), patch.object(core, "MAX_EDITED_REVISIONS", 1):
            older = self.opening
            self.service.open(self.source)
            self.opening = self.service.open(self.source)
            self.assert_status(404, self.service.download, **_address(older))
            original = self.opening
            self.opening = self.service.accept(_accept(self.opening, self.stage("one")))
            first = self.opening
            selected = self.service.selection(_selection(first, old="one"))
            preview = self.service.preview({**selected, "replacement": "two"})
            second = self.service.accept(_accept(first, preview))
            self.assert_status(404, self.service.download, **_address(first))
            self.assertEqual(self.source, self.service.download(**_address(original)))
            self.assertEqual(preview["outputSha256"], sha256(self.service.download(**_address(second))).hexdigest())

    def test_fixed_expiration_and_fifo_eviction(self):
        with patch.object(core, "monotonic", return_value=100) as clock, \
             patch.object(core, "MAX_SELECTIONS", 1), patch.object(core, "MAX_PREVIEWS", 1):
            self.opening = self.service.open(self.source)
            first = self.service.selection(_selection(self.opening))
            valid = self.service.selection(_selection(self.opening))
            self.assert_status(409, self.service.preview, {**first, "replacement": "one"})
            first = self.service.preview({**valid, "replacement": "one"})
            second = self.service.preview({**valid, "replacement": "two"})
            self.assert_status(409, self.service.accept, _accept(self.opening, first))
            clock.return_value += core.SELECTION_TTL
            self.assert_status(409, self.service.preview, {**valid, "replacement": "new"})
            clock.return_value = 100 + core.PREVIEW_TTL
            self.assert_status(409, self.service.accept, _accept(self.opening, second))
            self.assertEqual(self.source, self.service.download(**_address(self.opening)))
            clock.return_value = 100 + core.OPEN_TTL
            self.assert_status(404, self.service.download, **_address(self.opening))

    def test_invalid_and_oversized_packages_are_not_admitted(self):
        self.assert_status(422, self.service.open, b"not a ZIP")
        self.assert_status(413, self.service.open, b"x" * (core.MAX_DOCX + 1))
        with patch.object(core, "MAX_EXPANDED", 1024):
            self.assert_status(422, self.service.open, self.source)
        parts = _parts(self.source)
        declaration, markup = parts[_MAIN].split(b"?>", 1)
        parts[_MAIN] = declaration + b"?><!DOCTYPE w:document>" + markup
        output = BytesIO()
        with ZipFile(output, "w") as archive:
            for name, data in parts.items():
                archive.writestr(name, data)
        self.assert_status(422, self.service.open, output.getvalue())

    def test_output_must_reopen_under_projection_limit_before_review(self):
        total = sum(len(row["text"]) for row in self.opening["rows"])
        with patch.object(core, "MAX_ROW_TEXT", total):
            self.assert_status(413, self.stage, "longer")
            self.assertEqual(self.source, self.service.download(**_address(self.opening)))
            self.assertEqual("new", self.stage("new")["after"])
