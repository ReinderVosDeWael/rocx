import io
import os
import select
import signal
import textwrap
import subprocess
import sys
import tempfile
import unittest
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from concurrent.futures import ThreadPoolExecutor
from importlib.util import find_spec
from pathlib import Path
from threading import Barrier, Event
from unittest.mock import ANY, patch
from uuid import uuid4

from tools import check_editor_browser as runner
from tools.pg_test_library import MANAGED_SCHEMA_ENV, owned_library, temporary_library


class BrowserRunnerTests(unittest.TestCase):
    def test_focused_text_run_needs_neither_library_nor_proofreading(self):
        script = "smoke_rewrite_demo.py"
        with (
            patch.dict(os.environ, {
                "ROCX_AI_API_KEY": "provider",
                "ROCX_DATABASE_URL": "library",
                "ROCX_TEST_DATABASE_URL": "test-library",
                MANAGED_SCHEMA_ENV: "public",
                "ROCX_LANGUAGETOOL_URL": "http://configured.invalid",
            }, clear=True),
            patch.object(runner, "ASSETS"),
            patch.object(runner.shutil, "which", return_value="geckodriver"),
            patch.object(runner, "proofreading_service") as proofreading,
            patch.object(runner, "run_suite") as suite,
        ):
            runner.main(["--core", "--only", script, "--only", script, "--jobs", "1"])
            suite.assert_called_once_with([script], preserving=True, test_database_url="test-library",
                                          jobs=1, stopping=ANY)
            proofreading.assert_not_called()
            self.assertNotIn("ROCX_AI_API_KEY", os.environ)
            self.assertNotIn("ROCX_DATABASE_URL", os.environ)
            self.assertNotIn("ROCX_TEST_DATABASE_URL", os.environ)
            self.assertNotIn(MANAGED_SCHEMA_ENV, os.environ)
            self.assertEqual(os.environ["ROCX_LANGUAGETOOL_URL"], "")

    def test_library_selection_requires_its_test_database(self):
        stderr = io.StringIO()
        with patch.dict(os.environ, clear=True), redirect_stderr(stderr), self.assertRaises(SystemExit) as exc:
            runner.main(["--core", "--only", "smoke_library_conflict.py"])
        self.assertEqual(exc.exception.code, 2)
        self.assertIn("ROCX_TEST_DATABASE_URL", stderr.getvalue())

    def test_focused_proofreading_uses_only_disposable_service(self):
        active = False
        url = "http://127.0.0.1:12345"

        @contextmanager
        def proofreading(stopping):
            nonlocal active
            active = True
            try:
                yield url
            finally:
                active = False

        def run_selected(scripts, **kwargs):
            self.assertTrue(active)
            self.assertEqual(scripts, [runner.LANGUAGE_SMOKE])
            self.assertEqual(os.environ["ROCX_LANGUAGETOOL_URL"], url)

        with (
            patch.dict(os.environ, {"ROCX_LANGUAGETOOL_URL": "http://configured.invalid"}, clear=True),
            patch.object(runner, "ASSETS"),
            patch.object(runner.shutil, "which", return_value="geckodriver"),
            patch.object(runner, "proofreading_service", side_effect=proofreading) as service,
            patch.object(runner, "run_suite", side_effect=run_selected) as suite,
        ):
            runner.main(["--only", runner.LANGUAGE_SMOKE])
            service.assert_called_once_with(ANY)
            suite.assert_called_once()
            self.assertFalse(active)

    def test_parallel_scenarios_receive_separate_servers_and_profiles(self):
        scripts = ("smoke_editor_demo.py", runner.LANGUAGE_SMOKE)
        profiles = []
        launches = {}
        both_running = Barrier(len(scripts), timeout=5)

        @contextmanager
        def driver(profile, output, stopping):
            self.assertTrue(Path(profile).is_dir())
            profiles.append(profile)
            yield f"driver-for-{Path(profile).name}", lambda: None

        def smoke(command, env, output, stopping, *, stop_library_browser):
            name = command[2].name
            launches[name] = command[3:]
            self.assertNotIn("ROCX_TEST_DATABASE_URL", env)
            both_running.wait()
            output.write(f"child output for {name}\n")

        output = io.StringIO()
        with (
            patch.dict(os.environ, clear=True),
            patch.object(runner, "webdriver", side_effect=driver),
            patch.object(runner, "run_child", side_effect=smoke),
            redirect_stdout(output),
        ):
            runner.run_suite(scripts, preserving=True, test_database_url="test-library", jobs=2, stopping=Event())

        first, language = (launches[script] for script in scripts)
        self.assertTrue(all(args[0].startswith("http://127.0.0.1:") for args in (first, language)))
        self.assertNotEqual(first[0], language[0])
        self.assertNotEqual(first[2], language[2])
        self.assertEqual(first[3:], [])
        self.assertEqual(language[3:], ["--preserving"])
        self.assertEqual(len(set(profiles)), 2)
        self.assertTrue(all(not Path(profile).exists() for profile in profiles))
        for script in scripts:
            self.assertRegex(output.getvalue(), rf"--- {script}: PASS [^\n]+\nchild output for {script}\n")

    def test_parallel_failure_does_not_launch_pending_scenarios(self):
        first_batch = ("smoke_editor_demo.py", "smoke_rewrite_demo.py")
        later = "smoke_workspace_tools.py"
        both_running = Barrier(len(first_batch), timeout=5)

        def run(script, *args):
            if script in first_batch:
                both_running.wait()
                raise subprocess.CalledProcessError(1, [script])

        with (
            patch.object(runner, "run_smoke", side_effect=run) as smoke,
            self.assertRaises(subprocess.CalledProcessError),
        ):
            runner.run_suite((*first_batch, later), preserving=False, test_database_url="", jobs=2, stopping=Event())

        self.assertCountEqual([call.args[0] for call in smoke.call_args_list], first_batch)

    def test_interrupt_during_executor_join_after_failure_reaches_other_worker(self):
        stopping = runner.StopRequest()
        ready = Event()
        finished = Event()
        wait_for_stop = Event()
        failure = subprocess.CalledProcessError(7, ["first"])
        original_exit = ThreadPoolExecutor.__exit__

        def smoke(script, *args):
            if script == "first":
                self.assertTrue(ready.wait(5), "second worker did not start")
                raise failure
            ready.set()
            self.assertTrue(wait_for_stop.wait(5), "executor did not enter join")
            if stopping.is_set():
                finished.set()

        def interrupt_at_join(pool, kind, error, traceback):
            self.assertIs(error, failure)
            stopping.record(signal.SIGINT)
            wait_for_stop.set()
            return original_exit(pool, kind, error, traceback)

        with (
            patch.object(runner, "run_smoke", side_effect=smoke),
            patch.object(ThreadPoolExecutor, "__exit__", interrupt_at_join),
            self.assertRaises(subprocess.CalledProcessError) as exc,
        ):
            runner.run_suite(["first", "other"], preserving=False, test_database_url="",
                             jobs=2, stopping=stopping)
        self.assertIs(exc.exception, failure)
        self.assertTrue(finished.is_set())

    def test_group_cleanup_escalates_after_leader_exits(self):
        descendant = "import signal,time; signal.signal(signal.SIGTERM, signal.SIG_IGN); print('ready', flush=True); time.sleep(30)"
        parent = textwrap.dedent(f"""
            import subprocess,sys,time
            subprocess.Popen([sys.executable, '-c', {descendant!r}])
            time.sleep(30)
        """)
        with subprocess.Popen([sys.executable, "-c", parent], start_new_session=True,
                              stdout=subprocess.PIPE, text=True) as leader:
            try:
                self.assertTrue(select.select([leader.stdout], [], [], 10)[0], "descendant did not start")
                self.assertEqual(leader.stdout.readline(), "ready\n")
            finally:
                runner.stop_group(leader)
            self.assertEqual(leader.returncode, -signal.SIGTERM)
            self.assertTrue(select.select([leader.stdout], [], [], 5)[0], "descendant still owns pipe")
            self.assertEqual(leader.stdout.read(), "")

    def test_child_keeps_nonzero_status_and_both_output_streams(self):
        command = [sys.executable, "-u", "-c",
                   'import sys; print("stdout"); print("stderr", file=sys.stderr); sys.exit(7)']
        with tempfile.TemporaryFile(mode="w+") as output:
            with self.assertRaises(subprocess.CalledProcessError) as exc:
                runner.run_child(command, os.environ.copy(), output, Event())
            self.assertEqual(exc.exception.returncode, 7)
            output.seek(0)
            self.assertEqual(output.read(), "stdout\nstderr\n")

    def test_interrupted_child_can_finish_cleanup(self):
        command = [sys.executable, "-u", "-c", """
import time
try:
    print("ready")
    time.sleep(30)
except KeyboardInterrupt:
    pass
finally:
    print("cleanup finished")
"""]
        stopping = Event()
        read_fd, write_fd = os.pipe()
        with os.fdopen(read_fd) as reader:
            with os.fdopen(write_fd, "w") as output, ThreadPoolExecutor() as pool:
                future = pool.submit(runner.run_child, command, os.environ.copy(), output, stopping, 30)
                try:
                    self.assertTrue(select.select([reader], [], [], 10)[0], "child did not start")
                    self.assertEqual(reader.readline(), "ready\n")
                finally:
                    stopping.set()
                with self.assertRaises(InterruptedError):
                    future.result(timeout=10)
            self.assertEqual(reader.read(), "cleanup finished\n")

    def test_library_interruption_stops_browser_and_escalates_smoke_group(self):
        stopping = Event()
        with patch.object(runner.subprocess, "Popen") as popen, patch.object(runner, "stop_group") as group:
            process = popen.return_value
            process.poll.side_effect = stopping.set
            process.wait.side_effect = subprocess.TimeoutExpired(["library-smoke"], 20)
            browser_stopped = Event()
            with self.assertRaises(InterruptedError):
                runner.run_child(["library-smoke"], {}, None, stopping,
                                 stop_library_browser=browser_stopped.set)
            self.assertTrue(browser_stopped.is_set())
            process.wait.assert_called_once_with(timeout=20)
            process.send_signal.assert_not_called()
            group.assert_called_once_with(process)

    def test_timeout_reports_command_after_process_group_cleanup(self):
        command = ["timed-out-smoke"]
        with patch.object(runner.subprocess, "Popen") as popen, patch.object(runner, "stop_group") as group:
            process = popen.return_value
            process.poll.return_value = None
            process.wait.side_effect = subprocess.TimeoutExpired(command, 20)
            with self.assertRaises(subprocess.TimeoutExpired) as exc:
                runner.run_child(command, {}, None, Event(), timeout=0)
            self.assertEqual(exc.exception.cmd, command)
            self.assertEqual(exc.exception.timeout, 0)
            process.send_signal.assert_called_once_with(signal.SIGINT)
            group.assert_called_once_with(process)

    def test_library_child_owns_server_and_failure_keeps_output(self):
        script = "smoke_library_conflict.py"
        output = io.StringIO()

        def fail(command, env, output, stopping, *, stop_library_browser):
            self.assertEqual(command[3:], ["--driver", "test-driver"])
            self.assertEqual(env["ROCX_TEST_DATABASE_URL"], "scoped-library")
            self.assertEqual(env[MANAGED_SCHEMA_ENV], "test-schema")
            self.assertEqual(env["ROCX_LANGUAGETOOL_URL"], "")
            self.assertIsNotNone(stop_library_browser)
            output.write("original child traceback\n")
            raise subprocess.CalledProcessError(1, command)

        @contextmanager
        def driver(profile, output, stopping):
            yield "test-driver", lambda: None

        @contextmanager
        def library(source):
            self.assertEqual(source, "test-library")
            yield "scoped-library", "test-schema"

        with (
            patch.dict(os.environ, {"ROCX_LANGUAGETOOL_URL": "http://127.0.0.1:8081"}, clear=True),
            patch.object(runner, "webdriver", side_effect=driver),
            patch.object(runner, "owned_library", side_effect=library),
            patch.object(runner, "make_server") as make_server,
            patch.object(runner, "run_child", side_effect=fail) as start,
            redirect_stdout(output),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            runner.run_suite([script, "smoke_editor_demo.py"], preserving=True,
                             test_database_url="test-library", jobs=1, stopping=Event())

        make_server.assert_not_called()
        start.assert_called_once()
        self.assertIn(f"--- {script}: FAIL", output.getvalue())
        self.assertIn("original child traceback", output.getvalue())

    @unittest.skipUnless(find_spec("psycopg"), "requires psycopg")
    def test_supervised_schema_marker_never_grants_ddl_teardown(self):
        import psycopg
        from psycopg.conninfo import make_conninfo

        schema = f"rocx_test_{uuid4().hex}"
        with patch.object(psycopg, "connect") as connect:
            with (
                patch.dict(os.environ, {"ROCX_DATABASE_URL": "dbname=production", MANAGED_SCHEMA_ENV: schema}, clear=True),
                self.assertRaises(unittest.SkipTest),
                temporary_library(),
            ):
                self.fail("The application DSN was accepted as a test DSN")
            for marker in ("public", schema):
                dsn = make_conninfo("dbname=fixture", options=f"-csearch_path={marker}", application_name=marker)
                with patch.dict(os.environ, {"ROCX_TEST_DATABASE_URL": dsn, MANAGED_SCHEMA_ENV: marker}, clear=True):
                    if marker == "public":
                        with self.assertRaises(ValueError), temporary_library():
                            self.fail("An arbitrary schema was accepted")
                    else:
                        with temporary_library() as scoped:
                            self.assertEqual(scoped, dsn)
            connect.assert_not_called()

    @unittest.skipUnless(os.environ.get("ROCX_TEST_DATABASE_URL"), "requires explicit PostgreSQL test database")
    def test_wedged_library_timeout_drops_supervisor_schema(self):
        import psycopg

        source = os.environ["ROCX_TEST_DATABASE_URL"]
        lock = uuid4().int % (1 << 63)
        command = [sys.executable, "-u", "-c", textwrap.dedent("""
            import signal, sys
            import psycopg
            from tools.pg_test_library import temporary_library

            signal.signal(signal.SIGTERM, signal.SIG_IGN)
            with temporary_library() as dsn, psycopg.connect(dsn) as db:
                db.execute("CREATE TABLE timeout_witness (value int)")
                print("waiting for PostgreSQL lock")
                db.execute("SELECT pg_advisory_lock(%s)", (int(sys.argv[1]),))
        """), str(lock)]
        with (
            psycopg.connect(source, autocommit=True) as observer,
            owned_library(source) as (neighbor_dsn, neighbor_schema),
            psycopg.connect(neighbor_dsn, autocommit=True) as neighbor,
        ):
            observer.execute("SELECT pg_advisory_lock(%s)", (lock,))
            with tempfile.TemporaryFile(mode="w+") as output:
                with self.assertRaises(subprocess.TimeoutExpired):
                    with owned_library(source) as (scoped, schema):
                        env = {**os.environ, "ROCX_TEST_DATABASE_URL": scoped, MANAGED_SCHEMA_ENV: schema}
                        runner.run_child(command, env, output, Event(), timeout=3,
                                         stop_library_browser=lambda: None, grace=0.1)
                output.seek(0)
                self.assertEqual(output.read(), "waiting for PostgreSQL lock\n")
            exists, = observer.execute("SELECT to_regnamespace(%s) IS NOT NULL", (schema,)).fetchone()
            self.assertFalse(exists, f"Supervisor leaked {schema}")
            active, = observer.execute("SELECT count(*) FROM pg_stat_activity WHERE application_name = %s",
                                       (schema,)).fetchone()
            self.assertEqual(active, 0, f"Supervisor leaked a connection for {schema}")
            self.assertEqual(neighbor.execute("SELECT current_schema()").fetchone(), (neighbor_schema,))
