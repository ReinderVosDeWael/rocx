"""Guard against partial or stale catalog admission evidence."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile, ZipInfo

from check_catalog_layout import CATALOG_SUFFIXES, PREFIXES, identities, inventory, reconcile


class CatalogAuditTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.expected = {
            suffix: {"status": "rejected", "diagnostic": "first admission guard"}
            for suffix in CATALOG_SUFFIXES
        }
        for host, prefix in PREFIXES.items():
            for suffix in CATALOG_SUFFIXES:
                with ZipFile(self.root / (prefix + suffix), "w") as package:
                    package.writestr(ZipInfo("word/document.xml"), suffix)
        self.packages = {host: inventory(self.root, host) for host in PREFIXES}
        self.reports = {
            host: [{"artifact": str(path), **self.expected[suffix]} for suffix, path in paths.items()]
            for host, paths in self.packages.items()
        }

    def test_complete_catalog(self):
        self.assertEqual(identities(self.packages).keys(), self.expected.keys())
        reconcile(self.packages, self.reports, self.expected)

    def test_inventory_drift(self):
        first = self.packages["javascript"][CATALOG_SUFFIXES[0]]
        first.rename(first.with_name("all_features-javascript.new.docx"))
        with self.assertRaisesRegex(ValueError, "missing .*unexpected"):
            inventory(self.root, "javascript")

    def test_compare_full_zip_bytes(self):
        path = self.packages["python"][CATALOG_SUFFIXES[0]]
        with ZipFile(path, "a") as package:
            package.comment = b"container change with no changed payload"
        with self.assertRaisesRegex(ValueError, "ZIP container metadata/compression only"):
            identities(self.packages)

    def test_partial_and_duplicate_reports(self):
        with self.assertRaisesRegex(ValueError, "all three host reports"):
            reconcile(self.packages, {"rust": self.reports["rust"]}, self.expected)
        for rows in (self.reports["python"][:-1], self.reports["python"][1:] * 2,
                     [self.reports["python"][1], *self.reports["python"][1:]]):
            with self.subTest(rows=len(rows)), self.assertRaisesRegex(ValueError, "complete ordered"):
                reconcile(self.packages, {**self.reports, "python": rows}, self.expected)

    def test_new_admission_and_changed_diagnostic(self):
        first = self.reports["javascript"][0]
        for change in ({"status": "supported", "pages": 1},
                       {"status": "rejected", "diagnostic": "a different guard"}):
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, "expected .* got"):
                self.reports["javascript"][0] = {"artifact": first["artifact"], **change}
                reconcile(self.packages, self.reports, self.expected)

    def test_partial_baseline(self):
        self.expected.pop(CATALOG_SUFFIXES[0])
        with self.assertRaisesRegex(ValueError, "baseline must cover exactly"):
            reconcile(self.packages, self.reports, self.expected)


if __name__ == "__main__":
    unittest.main()
