"""Regression witnesses for validation shared by byte-identical catalog copies."""

import contextlib
import io
from pathlib import Path
import re
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch
from zipfile import ZipFile

import docx
from docx.oxml.ns import qn

with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1]), *sys.path]):
    import check_examples
    import check_javascript
    from validate_ooxml import Validator, default_directory


class CatalogValidationTests(unittest.TestCase):
    def setUp(self):
        self.parity = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))
        self.files = {}
        for suffix in check_examples.CATALOG_SUFFIXES:
            document = docx.Document()
            document.add_paragraph(suffix)
            # python-docx's default template omits the required zoom percentage.
            document.settings.element.find(qn("w:zoom")).set(qn("w:percent"), "100")
            stream = io.BytesIO()
            document.save(stream)
            with ZipFile(stream, "a") as archive:
                archive.comment = b"original catalog"
            self.files[suffix] = stream.getvalue()
        self.write_catalogs()

    def write_catalogs(self):
        references = self.parity / "catalog-references"
        catalogs = [(references, "all_features-rust"), (references, "all_features-python")]
        catalogs.extend((self.parity / runtime, "catalog") for runtime in check_javascript.RUNTIMES)
        for directory, stem in catalogs:
            directory.mkdir(exist_ok=True)
            for suffix, data in self.files.items():
                (directory / f"{stem}{suffix}").write_bytes(data)

    def test_compares_full_zip_in_each_consumer_before_validating(self):
        copies = [self.parity / "catalog-references/all_features-python.docx"]
        copies.extend(self.parity / runtime / "catalog.docx" for runtime in check_javascript.RUNTIMES)
        validator = Mock(spec=Validator)
        with patch.object(check_javascript, "verify_catalog_readback") as readback:
            for path in copies:
                with self.subTest(path=path):
                    # Change neither the part payloads nor the total file size.
                    with ZipFile(path, "a") as archive:
                        archive.comment = b"modified catalog"
                    self.assertEqual(path.stat().st_size, len(self.files[".docx"]))
                    with self.assertRaisesRegex(
                        AssertionError, rf"{re.escape(str(path))}: DOCX bytes differ.*ZIP container metadata/compression only"
                    ):
                        check_javascript.verify_catalog(validator, self.parity)
                    path.write_bytes(self.files[".docx"])
            validator.validate.assert_not_called()
            readback.assert_not_called()

    def test_catalog_inventory_rejects_missing_and_extra_runtime_outputs(self):
        directory = self.parity / check_javascript.RUNTIMES[-1]
        (directory / "catalog.docx").unlink()
        (directory / "catalog.extra.docx").write_bytes(self.files[".docx"])
        validator = Mock(spec=Validator)
        with self.assertRaisesRegex(AssertionError, r"missing=\['catalog\.docx'\].*unexpected=\['catalog\.extra\.docx'\]"):
            check_javascript.verify_catalog(validator, self.parity)
        validator.validate.assert_not_called()

    def test_equal_copies_do_not_mask_invalid_semantic_reference(self):
        # The valid DOCX inputs lack the catalog's required equation.
        validator = Mock(spec=Validator, **{"validate.return_value": []})
        with patch.object(check_javascript, "verify_catalog_readback",
                          wraps=check_examples.verify_catalog_readback) as readback:
            with self.assertRaises(AssertionError):
                check_javascript.verify_catalog(validator, self.parity)
            readback.assert_called_once_with(self.files)

    @unittest.skipUnless((default_directory() / "wml.xsd").is_file(), "Transitional schemas not installed")
    def test_validates_references_once_and_rejects_identical_invalid_packages(self):
        verifier = Validator(default_directory())
        validator = Mock(wraps=verifier)
        with patch.object(check_javascript, "verify_catalog_readback") as readback:
            check_javascript.verify_catalog(validator, self.parity)
            self.assertCountEqual(
                [call.args[0] for call in validator.validate.call_args_list], self.files.values()
            )
            readback.assert_called_once_with(self.files)

            # Keep all copies identical but make an internal relationship dangle.
            suffix = check_examples.CATALOG_SUFFIXES[-1]
            stream = io.BytesIO()
            with ZipFile(io.BytesIO(self.files[suffix])) as original, ZipFile(stream, "w") as invalid:
                for name in original.namelist():
                    data = original.read(name)
                    if name == "word/_rels/document.xml.rels":
                        data = data.replace(b'Target="styles.xml"', b'Target="missing.xml"')
                    invalid.writestr(name, data)
            self.files[suffix] = stream.getvalue()
            self.write_catalogs()
            readback.reset_mock()
            with self.assertRaisesRegex(
                AssertionError, r"all_features-rust\.controls\.docx: missing relationship target word/missing\.xml"
            ):
                check_javascript.verify_catalog(validator, self.parity)
            readback.assert_not_called()

    def test_examples_qualify_once_with_or_without_javascript(self):
        references = self.parity / "catalog-references"
        rust, python = (references / f"all_features-{name}.docx" for name in ("rust", "python"))
        arguments = ["check_examples.py"]
        with (
            patch.object(check_examples, "generate", return_value=(rust, python)),
            patch.object(check_examples, "verify_inventory"),
            patch.object(check_examples, "verify_catalog_readback") as readback,
        ):
            with patch.object(sys, "argv", arguments):
                check_examples.main()
            readback.assert_called_once_with(self.files)
            readback.reset_mock()
            for runtime in check_javascript.RUNTIMES:
                directory = self.parity / runtime
                arguments.extend(("--javascript-dir", str(directory)))
                for suffix, data in self.files.items():
                    (directory / f"all_features-javascript{suffix}").write_bytes(data)
            with patch.object(sys, "argv", arguments):
                check_examples.main()
            readback.assert_called_once_with(self.files)
