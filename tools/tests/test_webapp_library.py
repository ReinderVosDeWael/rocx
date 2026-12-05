from concurrent.futures import ThreadPoolExecutor
from contextlib import nullcontext
from hashlib import sha256
from threading import Barrier
from time import monotonic, sleep
import unittest

from tools.pg_test_library import temporary_library


class LibraryTests(unittest.TestCase):
    def setUp(self):
        self.dsn = self.enterContext(temporary_library())
        from tools import webapp_library

        self.storage = webapp_library
        self.library = self.new_store()

    def new_store(self):
        return self.storage.Library(self.dsn)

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
        with self.assertRaises(self.storage.LibraryError) as error:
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
        saved = self.new_store().save(**edit)
        self.assertNotEqual(saved["revision"], created["revision"])
        expected = {
            "document": created["document"],
            "revision": saved["revision"],
            "name": edit["name"],
            "sha256": sha256(edit["data"]).hexdigest(),
        }
        reopened = self.new_store()
        self.assertEqual(saved, expected)
        self.assertEqual(reopened.recent(), {"documents": [expected]})
        self.assertEqual(
            reopened.load(created["document"]), (expected, first["original"], edit["data"])
        )

    def test_lost_create_acknowledgement_does_not_duplicate_document(self):
        first = self.first_payload()
        lost_receipt = self.library.save(**first)
        reopened = self.new_store()
        self.assertEqual(reopened.save(**first), lost_receipt)
        self.assertEqual(reopened.recent(), {"documents": [lost_receipt]})

    def test_stale_exact_retries_return_old_receipts_without_changing_head(self):
        first = self.first_payload()
        created = self.library.save(**first)
        edit = self.update_payload(created)
        edited = self.library.save(**edit)
        latest = self.update_payload(edited, request_id="third", data=b"third edit")
        head = self.library.save(**latest)
        reopened = self.new_store()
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
        reopened = self.new_store()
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
        head = self.new_store().save(**winner)
        conflict = self.update_payload(created, request_id="loser", data=b"losing edit")
        for base in (created["revision"], other["revision"]):
            self.assert_status(409, self.library.save, **(conflict | {"base": base}))
        self.assertEqual(self.library.recent(), {"documents": [head, other]})
        self.assertEqual(
            self.library.load(created["document"]), (head, first["original"], winner["data"])
        )

    def test_restore_replays_receipt_and_preserves_history_original_and_identity(self):
        first = self.first_payload()
        created = self.library.save(**first)
        head = self.library.save(**self.update_payload(created))
        other = self.library.save(**self.first_payload(request_id="other"))
        document = created["document"]
        restore = dict(document=document, base=head["revision"], revision=created["revision"], request_id="restore")
        self.assertEqual({"revisions": [head, created]}, self.library.history(document))
        self.assertEqual({"revisions": [other]}, self.library.history(other["document"]))
        self.assert_status(400, self.library.history, "../invalid")
        self.assert_status(404, self.library.history, "unknown")
        self.assert_status(404, self.library.restore, **(restore | {"revision": other["revision"]}))
        self.assert_status(409, self.library.restore, **(restore | {"request_id": first["request_id"]}))
        restored = self.library.restore(**restore)
        self.assertNotIn(restored["revision"], (created["revision"], head["revision"]))
        self.assertEqual(created | {"revision": restored["revision"]}, restored)
        self.assertEqual((restored, first["original"], first["data"]), self.library.load(document))
        reopened = self.new_store()
        self.assert_status(409, reopened.restore, **(restore | {"request_id": "stale"}))
        self.assert_status(409, reopened.restore, **(restore | {"revision": head["revision"]}))
        self.assert_status(409, reopened.save, **self.update_payload(restored, request_id="restore"))
        latest = reopened.restore(**(restore | {
            "base": restored["revision"], "revision": head["revision"], "request_id": "stale",
        }))
        self.assertEqual(restored, reopened.restore(**restore))
        self.assertEqual({"revisions": [latest, restored, head, created]}, reopened.history(document))
        self.assertEqual({"documents": [latest, other]}, reopened.recent())

    def await_blocked_writers(self, lock, jobs, *, timeout=5):
        deadline = monotonic() + timeout
        while True:
            backends = lock.execute("""
                SELECT pid FROM pg_stat_activity
                WHERE datname = current_database()
                  AND application_name = current_setting('application_name')
                  AND wait_event_type = 'Lock'
                  AND pid <> pg_backend_pid()
                """).fetchall()
            if len(backends) == len(jobs):
                return
            if monotonic() >= deadline or any(job.done() for job in jobs):
                self.fail(f"Expected {len(jobs)} blocked PostgreSQL writers, found {len(backends)}")
            # pg_stat_activity is cached for the current transaction.
            lock.execute("SELECT pg_stat_clear_snapshot()")
            sleep(0.01)

    def concurrent_writes(self, first, second, *, second_action="save"):
        """Observe both independent PostgreSQL backends blocked before release."""
        import psycopg

        class ObservedWriter(self.storage.Library):
            # The test deliberately blocks these connections. Its 5 s watcher
            # must be able to release the lock before either request times out.
            _TRANSACTION_TIMEOUTS = "SET LOCAL statement_timeout = '12s'; SET LOCAL lock_timeout = '10s'"

        stores = (ObservedWriter(self.dsn), ObservedWriter(self.dsn))
        barrier = Barrier(2, timeout=5)

        def writer(store, action, payload):
            barrier.wait()
            try:
                return getattr(store, action)(**payload), payload.get("data")
            except self.storage.LibraryError as error:
                return error.status, None

        with ThreadPoolExecutor(max_workers=2) as pool:
            with psycopg.connect(self.dsn, autocommit=True) as lock:
                lock.execute("BEGIN")
                lock.execute("LOCK TABLE revisions IN ACCESS EXCLUSIVE MODE")
                jobs = [
                    pool.submit(writer, store, action, payload)
                    for store, action, payload in zip(stores, ("save", second_action), (first, second), strict=True)
                ]
                try:
                    self.await_blocked_writers(lock, jobs)
                finally:
                    lock.execute("ROLLBACK")
            return [job.result(timeout=5) for job in jobs]

    def test_sustained_contention_is_retryable_without_a_duplicate_receipt(self):
        import psycopg

        with self.library._transaction(write=True) as db:
            self.assertEqual(db.execute("SHOW statement_timeout").fetchone(), ("5s",))
            self.assertEqual(db.execute("SHOW lock_timeout").fetchone(), ("2s",))

        payload = self.first_payload()
        with ThreadPoolExecutor(max_workers=1) as pool:
            with psycopg.connect(self.dsn) as holder:
                holder.execute("LOCK TABLE blobs IN ACCESS EXCLUSIVE MODE")
                # The holder cannot release until the real product writer
                # reports a bounded failure. No elapsed sleep drives the test.
                pending = pool.submit(self.library.save, **payload)
                self.await_blocked_writers(holder, [pending])
                with self.assertRaises(self.storage.LibraryError) as failure:
                    pending.result(timeout=5)
                self.assertEqual((failure.exception.status, str(failure.exception)),
                                 (503, "Document library is unavailable"))

        reopened = self.new_store()
        self.assertEqual(reopened.recent(), {"documents": []})
        receipt = reopened.save(**payload)
        self.assertEqual(self.library.save(**payload), receipt)
        self.assertEqual(reopened.recent(), {"documents": [receipt]})
        self.assertEqual(reopened.load(receipt["document"]),
                         (receipt, payload["original"], payload["data"]))

    def test_two_simultaneous_writers_can_advance_the_same_parent_only_once(self):
        first = self.first_payload()
        created = self.library.save(**first)
        results = self.concurrent_writes(
            self.update_payload(created, request_id="writer-a", data=b"edit A"),
            self.update_payload(created, request_id="writer-b", data=b"edit B"),
        )
        successes = [result for result in results if result[1] is not None]
        self.assertEqual(len(successes), 1)
        self.assertIn((409, None), results)
        (head, data), = successes
        self.assertEqual(self.library.recent(), {"documents": [head]})
        self.assertEqual(self.library.load(created["document"]), (head, first["original"], data))

    def test_simultaneous_create_with_same_request_returns_one_durable_receipt(self):
        first = self.first_payload()
        left, right = self.concurrent_writes(first, first)
        self.assertEqual(left, right)
        created, data = left
        self.assertEqual(first["data"], data)
        reopened = self.new_store()
        self.assertEqual(reopened.save(**first), created)
        self.assertEqual(reopened.recent(), {"documents": [created]})
        self.assertEqual(reopened.load(created["document"]), (created, first["original"], first["data"]))

    def test_simultaneous_save_and_restore_cannot_both_advance_the_head(self):
        first = self.first_payload()
        created = self.library.save(**first)
        head = self.library.save(**self.update_payload(created))
        document = created["document"]
        save = self.update_payload(head, request_id="new-save", data=b"third edit")
        results = self.concurrent_writes(save, {
            "document": document, "base": head["revision"],
            "revision": created["revision"], "request_id": "competing-restore",
        }, second_action="restore")
        self.assertIn((409, None), results)
        (winner, data), = [result for result in results if isinstance(result[0], dict)]
        self.assertEqual({"revisions": [winner, head, created]}, self.library.history(document))
        self.assertEqual((winner, first["original"], data or first["data"]), self.library.load(document))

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
            (400, "name", "x" * (self.storage.MAX_NAME_BYTES + 1)),
            (400, "name", "é" * (self.storage.MAX_NAME_BYTES // 2 + 1)),
            (400, "request_id", ""),
            (400, "request_id", "/path"),
            (400, "request_id", "x" * (self.storage.MAX_ID_LENGTH + 1)),
            (400, "original", None),
            (400, "data", b""),
            (400, "data", "not bytes"),
            (413, "data", b"x" * (self.storage.MAX_DOCX + 1)),
            (413, "original", b"x" * (self.storage.MAX_DOCX + 1)),
        ):
            with self.subTest(status=status, field=field, value_type=type(value)):
                self.assert_status(status, self.library.save, **self.first_payload(**{field: value}))
        self.assert_status(400, self.library.load, "../private")
        self.assert_status(404, self.library.load, "missing")
        self.assert_status(
            404, self.library.save, **self.first_payload(document="missing", base="revision")
        )
        self.assertEqual(self.library.recent(), {"documents": []})


class TemporaryLibraryTests(unittest.TestCase):
    def test_schema_isolation_and_cleanup_on_success_and_failure(self):
        with temporary_library() as observer_dsn:
            import psycopg

            class TestFailure(Exception):
                pass

            with psycopg.connect(observer_dsn, autocommit=True) as observer:
                observer.execute("CREATE TABLE witness (observed boolean)")
                observer_schema = observer.execute("SELECT current_schema()").fetchone()[0]
                for failure in (False, True):
                    with self.subTest(failure=failure):
                        expected = self.assertRaises(TestFailure) if failure else nullcontext()
                        with expected, temporary_library() as inner_dsn:
                            with psycopg.connect(inner_dsn) as inner:
                                schema, witness = inner.execute(
                                    "SELECT current_schema(), to_regclass('witness')"
                                ).fetchone()
                                self.assertNotEqual(observer_schema, schema)
                                self.assertIsNone(witness)
                                inner.execute("CREATE TABLE witness (test_only boolean)")
                            if failure:
                                raise TestFailure("test body failed")
                        self.assertIsNone(observer.execute(
                            "SELECT to_regnamespace(%s)", (schema,)
                        ).fetchone()[0])


if __name__ == "__main__":
    unittest.main()
