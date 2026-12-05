"""History over real CoreEdits snapshots made from an independent DOCX."""

from concurrent.futures import ThreadPoolExecutor
import json
import unittest
from unittest.mock import patch
from urllib.parse import urlencode

from tools import serve_editor_demo as demo, webapp_core_edits as core
from tools.tests.test_webapp_core_edits import _accept, _address, _fixture, _selection
from tools.tests.test_webapp_core_http import request, serving


@unittest.skipIf(core.ImportedDocument is None, "native rocx editor unavailable")
class RevisionHistoryTests(unittest.TestCase):
    def setUp(self):
        self.store = core.CoreEdits()
        self.source = _fixture()
        self.original = self.store.open(self.source)

    def entries(self, model):
        return self.store.history(_address(model))["entries"]

    def restore(self, model, target):
        return self.store.restore({**_address(model), "target": target["revision"]})

    def preview(self, model, old, replacement):
        selected = self.store.selection(_selection(model, end=2 + len(old), old=old))
        return self.store.preview({**selected, "replacement": replacement})

    def edit(self, model, old, replacement):
        return self.store.accept(_accept(model, self.preview(model, old, replacement)))

    def assert_status(self, status, method, *args):
        with self.assertRaises(core.CoreEditError) as error:
            method(*args)
        self.assertEqual(status, error.exception.status, error.exception.message)

    def test_list_download_and_restore_exact_bytes_with_fresh_ids(self):
        initial, = self.entries(self.original)
        self.assertEqual({
            "revision": self.original["revision"],
            "sourceSha256": self.original["sourceSha256"],
            "current": True,
            "original": True,
        }, initial)
        first = self.edit(self.original, "old", "one")
        first_bytes = self.store.download(**_address(first))
        second = self.edit(first, "one", "two")
        self.assertEqual([
            {"revision": second["revision"], "sourceSha256": second["sourceSha256"],
             "current": True, "original": False},
            {"revision": first["revision"], "sourceSha256": first["sourceSha256"],
             "current": False, "original": False},
            {**initial, "current": False},
        ], self.entries(second))
        other = self.store.open(self.source)
        other_head = self.edit(other, "old", "separate")
        other_history = self.entries(other_head)
        pending = self.preview(second, "two", "uncommitted")

        restored = self.restore(second, first)
        self.assertNotIn(restored["revision"], {first["revision"], second["revision"]})
        self.assertEqual(first["sourceSha256"], restored["sourceSha256"])
        self.assertEqual(first_bytes, self.store.download(**_address(restored)))
        self.assertEqual(first["rows"][3]["text"], restored["rows"][3]["text"])
        self.assertNotEqual(first["rows"][3]["id"], restored["rows"][3]["id"])
        self.assert_status(409, self.store.accept, _accept(restored, pending))
        self.assertEqual(second["sourceSha256"], self.store.undo(_address(restored))["sourceSha256"])

        # Start from the current head of a distinct opening to test target isolation.
        self.assert_status(404, self.restore, other_head, self.original)
        self.assertEqual(other_history, self.entries(other_head))
        reverted = self.restore(other_head, other)
        self.assertNotEqual(other["revision"], reverted["revision"])
        self.assertEqual(self.source, self.store.download(**_address(reverted)))
        newest, _, original = self.entries(reverted)
        self.assertTrue(newest["current"])
        self.assertFalse(newest["original"])
        self.assertTrue(original["original"])
        self.assertFalse(original["current"])
        self.assertEqual(newest["sourceSha256"], original["sourceSha256"])
        self.assertEqual(self.source, self.store.download(**_address(self.original)))

    def test_evicted_revision_is_neither_listed_downloadable_nor_restorable(self):
        with patch.object(core, "MAX_EDITED_REVISIONS", 1):
            first = self.edit(self.original, "old", "one")
            second = self.edit(first, "one", "two")
            before = self.entries(second)
            self.assertEqual([second["revision"], self.original["revision"]],
                             [entry["revision"] for entry in before])
            self.assert_status(404, lambda: self.store.download(**_address(first)))
            self.assert_status(404, self.restore, second, first)
            self.assertEqual(before, self.entries(second))
            self.assertEqual(self.source, self.store.download(**_address(self.original)))

    def test_compare_and_swap_rejects_repeated_restore_even_with_matching_bytes(self):
        head = self.edit(self.original, "old", "one")
        restored = self.restore(head, self.original)
        self.assertEqual(self.original["sourceSha256"], restored["sourceSha256"])
        self.assert_status(409, self.restore, self.original, restored)
        self.assert_status(409, self.entries, head)

        def restore_current(_):
            try:
                return self.restore(restored, restored)
            except core.CoreEditError as error:
                return error.status

        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(restore_current, range(2)))
        self.assertEqual(1, results.count(409))
        winner, = (result for result in results if isinstance(result, dict))
        self.assertNotEqual(restored["revision"], winner["revision"])
        self.assertEqual(self.source, self.store.download(**_address(winner)))
        self.assertNotEqual(winner["revision"], self.store.undo(_address(winner))["revision"])

    def test_expired_or_new_process_store_has_no_session_history(self):
        with patch.object(core, "monotonic", return_value=100) as clock:
            opening = self.store.open(self.source)
            clock.return_value += core.OPEN_TTL
            self.assert_status(409, self.entries, opening)
            self.assert_status(409, self.restore, opening, opening)
        self.store = core.CoreEdits()
        self.assert_status(409, self.entries, self.original)

    def test_rejects_unexpected_fields_and_invalid_handles(self):
        address = _address(self.original)
        self.assert_status(400, self.store.history, {**address, "extra": True})
        self.assert_status(400, self.store.history, {**address, "opening": ""})
        self.assert_status(400, self.store.restore, address)
        self.assert_status(400, self.store.restore, {**address, "target": None})

    def test_http_lists_downloads_and_restores_session_revisions(self):
        with patch.object(demo, "load_core_edits", return_value=(self.store, core.CoreEditError)):
            server = demo.make_server(0)
        with serving(server) as port:
            def post(action, payload, expected=200):
                status, headers, data = request(
                    port, "POST", f"/api/core/{action}", json.dumps(payload),
                    {"Content-Type": "application/json", "Origin": f"http://127.0.0.1:{port}"},
                )
                self.assertEqual(expected, status, data)
                self.assertEqual("no-store", headers["Cache-Control"])
                return data

            head = self.edit(self.original, "old", "edited")
            entries = post("history", _address(head))["entries"]
            current, original = entries
            self.assertTrue(current["current"])
            self.assertTrue(original["original"])
            payload = {**_address(head), "target": original["revision"]}
            restored = post("restore", payload)
            self.assertNotEqual(head["revision"], restored["revision"])
            self.assertEqual(original["sourceSha256"], restored["sourceSha256"])
            post("restore", payload, expected=409)
            status, headers, data = request(port, "GET", "/api/core/download?" + urlencode(_address(restored)))
            self.assertEqual(200, status)
            self.assertEqual("no-store", headers["Cache-Control"])
            self.assertEqual(self.source, data)
