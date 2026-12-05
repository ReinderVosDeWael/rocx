from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import os
from pathlib import Path
import stat
from tempfile import TemporaryDirectory
from threading import Barrier
import unittest

from tools.webapp_library import Library, LibraryError, MAX_DOCX, MAX_ID_LENGTH, MAX_NAME_BYTES


class LibraryTests(unittest.TestCase):
    def setUp(self):
        temporary = TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.path = Path(temporary.name) / "library.sqlite3"
        self.library = Library(self.path)

    def first_payload(self, **changes):
        return {
            "document": None,
            "base": None,
            "name": "Report.docx",
            "request_id": "first",
            "original": b"\x00original\xff",
            "data": b"\x00first edit\xff",
        } | changes

    def update_payload(self, parent, **changes):
        return {
            "document": parent["document"],
            "base": parent["revision"],
            "name": "Updated.docx",
            "request_id": "second",
            "original": None,
            "data": b"\x00second edit\xff",
        } | changes

    def assert_status(self, status, method, *args, **kwargs):
        with self.assertRaises(LibraryError) as error:
            method(*args, **kwargs)
        self.assertEqual(error.exception.status, status)

    def test_restart_loads_exact_original_and_current_bytes(self):
        self.assertEqual(self.library.recent(), {"documents": []})
        first = self.first_payload()
        created = self.library.save(**first)
        self.assertEqual(
            self.library.load(created["document"]), (created, first["original"], first["data"])
        )
        edit = self.update_payload(created, name="Budget – final 📄.docx")
        saved = Library(self.path).save(**edit)
        self.assertNotEqual(saved["revision"], created["revision"])
        expected = {
            "document": created["document"],
            "revision": saved["revision"],
            "name": edit["name"],
            "sha256": sha256(edit["data"]).hexdigest(),
        }
        reopened = Library(self.path)
        self.assertEqual(saved, expected)
        self.assertEqual(reopened.recent(), {"documents": [expected]})
        self.assertEqual(
            reopened.load(created["document"]), (expected, first["original"], edit["data"])
        )

    def test_lost_create_acknowledgement_does_not_duplicate_document(self):
        first = self.first_payload()
        lost_receipt = self.library.save(**first)
        reopened = Library(self.path)
        self.assertEqual(reopened.save(**first), lost_receipt)
        self.assertEqual(reopened.recent(), {"documents": [lost_receipt]})

    def test_stale_exact_retries_return_old_receipts_without_changing_head(self):
        first = self.first_payload()
        created = self.library.save(**first)
        edit = self.update_payload(created)
        edited = self.library.save(**edit)
        latest = self.update_payload(edited, request_id="third", data=b"third edit")
        head = self.library.save(**latest)
        reopened = Library(self.path)
        self.assertEqual(reopened.save(**first), created)
        self.assertEqual(reopened.save(**edit), edited)
        self.assertEqual(reopened.recent(), {"documents": [head]})
        self.assertEqual(
            reopened.load(created["document"]), (head, first["original"], latest["data"])
        )

    def test_request_id_binds_every_payload_field(self):
        first = self.first_payload()
        created = self.library.save(**first)
        other = self.library.save(**self.first_payload(request_id="other"))
        edit = self.update_payload(created)
        edited = self.library.save(**edit)
        latest = self.library.save(**self.update_payload(edited, request_id="third"))
        reopened = Library(self.path)
        for field, value in (
            ("document", other["document"]),
            ("base", latest["revision"]),
            ("name", "Renamed.docx"),
            ("original", first["original"]),
            ("data", b"different edit"),
        ):
            with self.subTest(field=field):
                self.assert_status(409, reopened.save, **(edit | {field: value}))
        self.assertEqual(reopened.recent(), {"documents": [latest, other]})

    def test_stale_and_wrong_document_parents_cannot_overwrite(self):
        first = self.first_payload()
        created = self.library.save(**first)
        other = self.library.save(**self.first_payload(request_id="other"))
        winner = self.update_payload(created)
        head = Library(self.path).save(**winner)
        conflict = self.update_payload(created, request_id="loser", data=b"losing edit")
        for base in (created["revision"], other["revision"]):
            self.assert_status(409, self.library.save, **(conflict | {"base": base}))
        self.assertEqual(self.library.recent(), {"documents": [head, other]})
        self.assertEqual(
            self.library.load(created["document"]), (head, first["original"], winner["data"])
        )

    def test_two_simultaneous_writers_can_advance_the_same_parent_only_once(self):
        first = self.first_payload()
        created = self.library.save(**first)
        barrier = Barrier(2, timeout=5)

        def writer(request_id):
            instance = Library(self.path)
            payload = self.update_payload(created, request_id=request_id, data=request_id.encode())
            barrier.wait()
            try:
                return instance.save(**payload), payload["data"]
            except LibraryError as error:
                return error.status, None

        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(writer, ("writer-a", "writer-b")))
        successes = [result for result in results if result[1] is not None]
        self.assertEqual(len(successes), 1)
        self.assertIn((409, None), results)
        (head, data), = successes
        self.assertEqual(self.library.recent(), {"documents": [head]})
        self.assertEqual(self.library.load(created["document"]), (head, first["original"], data))

    def test_original_can_be_repeated_but_not_replaced(self):
        first = self.first_payload()
        created = self.library.save(**first)
        self.assert_status(
            409, self.library.save, **self.update_payload(created, original=b"different original")
        )
        self.assertEqual(self.library.recent(), {"documents": [created]})
        edit = self.update_payload(created, original=first["original"])
        saved = self.library.save(**edit)
        self.assertEqual(
            self.library.load(created["document"]), (saved, first["original"], edit["data"])
        )

    def test_invalid_values_do_not_create_documents(self):
        for status, field, value in (
            (400, "base", "unexpected"),
            (400, "document", "../private"),
            (400, "document", "missing-base"),
            (400, "name", False),
            (400, "name", " "),
            (400, "name", "line\nbreak"),
            (400, "name", "\ud800"),
            (400, "name", "x" * (MAX_NAME_BYTES + 1)),
            (400, "name", "é" * (MAX_NAME_BYTES // 2 + 1)),
            (400, "request_id", ""),
            (400, "request_id", "/path"),
            (400, "request_id", "x" * (MAX_ID_LENGTH + 1)),
            (400, "original", None),
            (400, "data", b""),
            (400, "data", "not bytes"),
            (413, "data", b"x" * (MAX_DOCX + 1)),
            (413, "original", b"x" * (MAX_DOCX + 1)),
        ):
            with self.subTest(status=status, field=field, value_type=type(value)):
                self.assert_status(status, self.library.save, **self.first_payload(**{field: value}))
        self.assert_status(400, self.library.load, "../private")
        self.assert_status(404, self.library.load, "missing")
        self.assert_status(
            404, self.library.save, **self.first_payload(document="missing", base="revision")
        )
        self.assertEqual(self.library.recent(), {"documents": []})

    @unittest.skipUnless(os.name == "posix", "Unix permission bits")
    def test_new_database_has_private_permissions_even_with_permissive_umask(self):
        path = self.path.with_name("private.sqlite3")
        umask = os.umask(0)
        try:
            Library(path).save(**self.first_payload())
        finally:
            os.umask(umask)
        self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600)


if __name__ == "__main__":
    unittest.main()
