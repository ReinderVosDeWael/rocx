"""Run with python -m unittest tools.tests.test_reviewed_replacement (python-docx required)."""

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from zipfile import ZipFile

from docx import Document
from lxml import etree

ROOT = Path(__file__).resolve().parents[2]
COMMAND = [
    "cargo", "run", "--quiet", "--locked", "-p", "rocx", "--example", "reviewed_replacement", "--",
]
MAIN = "word/document.xml"


def payloads(path):
    with ZipFile(path) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


class ReviewedReplacementTests(unittest.TestCase):
    def setUp(self):
        directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.source = directory / "source.docx"
        self.output = directory / "output.docx"

        fixture = Document()
        fixture.add_paragraph().add_run("Keep this bold").bold = True
        fixture.add_table(rows=1, cols=1).cell(0, 0).text = "Keep this cell"
        target = fixture.add_paragraph("🌱 ")
        target.add_run("old")
        target.add_run(" bold suffix").bold = True
        fixture.add_paragraph("old\tprotected")
        fixture.sections[0].header.paragraphs[0].text = "Keep this header"
        fixture.save(self.source)
        self.original = self.source.read_bytes()
        self.digest = hashlib.sha256(self.original).hexdigest()

    def apply(self, *, digest=None, block=2, start=2, end=5, old="old", output=None):
        return subprocess.run(
            [
                *COMMAND,
                str(self.source),
                str(self.output if output is None else output),
                self.digest if digest is None else digest,
                str(block),
                str(start),
                str(end),
                old,
                "new & 🌿",
            ],
            cwd=ROOT,
            text=True,
            capture_output=True,
            timeout=300,
        )

    def assert_rejected(self, expected_error, **changes):
        result = self.apply(**changes)
        self.assertNotEqual(0, result.returncode)
        self.assertIn(expected_error, result.stderr)

    def test_replaces_only_the_reviewed_text(self):
        result = self.apply()
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual(self.original, self.source.read_bytes())
        output = Document(self.output)
        bold, target, ineligible = output.paragraphs
        self.assertEqual("Keep this bold", bold.text)
        self.assertTrue(bold.runs[0].bold)
        self.assertEqual("🌱 new & 🌿 bold suffix", target.text)
        self.assertEqual(" bold suffix", target.runs[2].text)
        self.assertTrue(target.runs[2].bold)
        self.assertEqual("old\tprotected", ineligible.text)
        self.assertEqual("Keep this cell", output.tables[0].cell(0, 0).text)
        self.assertEqual("Keep this header", output.sections[0].header.paragraphs[0].text)

        before, after = payloads(self.source), payloads(self.output)
        before_xml = etree.fromstring(before.pop(MAIN))
        after_xml = etree.fromstring(after.pop(MAIN))
        self.assertEqual(before, after)  # Exact uncompressed payloads of all other ZIP members.
        ns = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
        selected = before_xml.find("./w:body/w:p[2]/w:r[2]/w:t", ns)
        self.assertEqual("old", selected.text)
        selected.text = "new & 🌿"
        # Ignore unused serializer namespace declarations, not content or format.
        self.assertEqual(
            etree.tostring(before_xml, method="c14n", exclusive=True),
            etree.tostring(after_xml, method="c14n", exclusive=True),
        )

    def test_rejects_stale_digest_even_when_reviewed_text_is_still_present(self):
        changed = Document(self.source)
        changed.core_properties.title = "Another saved revision"
        changed.save(self.source)
        current = self.source.read_bytes()
        self.assertNotEqual(self.original, current)
        self.assert_rejected("source SHA-256 mismatch")
        self.assertFalse(self.output.exists())
        self.assertEqual(current, self.source.read_bytes())

    def test_rejects_invalid_or_ineligible_targets_without_output(self):
        cases = (
            ("source SHA-256 must be 64 hex digits", {"digest": "not-a-digest"}),
            ("expected old text does not match", {"old": "stale"}),
            ("expected old text does not match", {"start": 1, "end": 4}),
            ("invalid original scalar range", {"end": 100}),
            ("invalid original scalar range", {"start": 5, "end": 5}),
            ("body index must identify a direct body paragraph", {"block": 1}),
            ("range requires a plain direct body paragraph", {"block": 3, "start": 0, "end": 3}),
        )
        for error, changes in cases:
            with self.subTest(changes=changes):
                self.assert_rejected(error, **changes)
                self.assertFalse(self.output.exists())
                self.assertEqual(self.original, self.source.read_bytes())

    def test_never_clobbers_existing_file_or_input_alias(self):
        self.output.write_bytes(b"existing output")
        alias = self.output.with_name("alias.docx")
        os.link(self.source, alias)
        for path in (self.output, self.source, alias):
            with self.subTest(path=path):
                self.assert_rejected("cannot create output", output=path)
        self.assertEqual(b"existing output", self.output.read_bytes())
        self.assertEqual(self.original, self.source.read_bytes())
        self.assertEqual(self.original, alias.read_bytes())
