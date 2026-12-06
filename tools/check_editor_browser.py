"""Run the built local editor and its Firefox checks in isolated scenarios."""

from concurrent.futures import FIRST_COMPLETED, ThreadPoolExecutor, wait
from contextlib import ExitStack, contextmanager
import argparse
from itertools import islice
import os
from pathlib import Path
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
from threading import Lock, Thread
from time import monotonic, sleep
from urllib.error import URLError
from urllib.request import urlopen

if __package__:
    from .editor_test_process import native_server
    from .pg_test_library import MANAGED_SCHEMA_ENV, owned_library
    from .serve_editor_demo import ASSETS, make_server
else:
    from editor_test_process import native_server
    from pg_test_library import MANAGED_SCHEMA_ENV, owned_library
    from serve_editor_demo import ASSETS, make_server


LANGUAGE_SMOKE = "smoke_language_editor.py"
LIBRARY_SMOKES = ("smoke_library_editor.py", "smoke_library_conflict.py")
TEXT_SMOKES = ("smoke_editor_demo.py", "smoke_rewrite_demo.py", "smoke_workspace_tools.py",
               "smoke_text_editing_tools.py", LANGUAGE_SMOKE)
CORE_SMOKES = ("smoke_core_review.py", "smoke_format_editor.py", "smoke_paragraph_editor.py",
               "smoke_direct_write.py", "smoke_writer_toolbar.py", *LIBRARY_SMOKES)


class StopRequest:
    signum = None

    def record(self, signum, _frame=None):
        # Record only: don't interrupt starting, joining, or cleaning up children.
        if self.signum is None:
            self.signum = signum

    def is_set(self):
        return self.signum is not None


def signal_group(proc, signum):
    try:
        os.killpg(proc.pid, signum)
    except ProcessLookupError:
        pass


def stop_group(proc):
    signal_group(proc, signal.SIGTERM)
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        pass
    # The process group can outlive its leader (notably Firefox under geckodriver).
    signal_group(proc, signal.SIGKILL)
    proc.wait(timeout=5)


@contextmanager
def proofreading_service(stopping):
    # Never send fixture text to a developer's configured endpoint. Exercise
    # the actual service boundary, on a fresh port, with the release runtime.
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    url = f"http://127.0.0.1:{port}"
    helper = Path(__file__).with_name("languagetool_runtime.py")
    proc = subprocess.Popen(
        [sys.executable, helper, "serve", "--port", str(port)], start_new_session=True,
    )
    try:
        deadline = monotonic() + 90
        while proc.poll() is None and monotonic() < deadline:
            if stopping.is_set():
                raise InterruptedError("Browser checks interrupted")
            try:
                with urlopen(f"{url}/v2/languages", timeout=2):
                    break
            except (OSError, URLError):
                sleep(0.2)
        else:
            raise RuntimeError("LanguageTool service did not become ready")
        yield url
    finally:
        stop_group(proc)


@contextmanager
def webdriver(profile, output, stopping):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    url = f"http://127.0.0.1:{port}"
    proc = subprocess.Popen(
        ["geckodriver", "--profile-root", profile, "--port", str(port)],
        stdout=output, stderr=subprocess.STDOUT, start_new_session=True,
    )
    stopped = False

    def stop():
        nonlocal stopped
        if not stopped:
            stopped = True
            stop_group(proc)

    try:
        deadline = monotonic() + 15
        while proc.poll() is None and monotonic() < deadline:
            if stopping.is_set():
                raise InterruptedError("Browser checks interrupted")
            try:
                with urlopen(f"{url}/status", timeout=1):
                    break
            except URLError:
                sleep(0.1)
        else:
            raise RuntimeError("geckodriver did not start")
        yield url, stop
    finally:
        stop()


@contextmanager
def editor_server():
    binary = os.environ.get("ROCX_TEST_NATIVE_EDITOR")
    if binary:
        with native_server(binary) as (base, _):
            yield base
        return
    with make_server(0) as server:
        thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}"
        finally:
            server.shutdown()
            thread.join()


def run_child(command, env, output, stopping, timeout=180, *, stop_library_browser=None, grace=20):
    # The runner handles terminal SIGINT. Let the smoke unwind its own browser,
    # subprocess servers and test schema before tearing down its dependencies.
    if stopping.is_set():
        raise InterruptedError("Browser checks interrupted")
    deadline = monotonic() + timeout
    proc = subprocess.Popen(
        command, env=env, stdout=output, stderr=subprocess.STDOUT, start_new_session=True,
    )
    try:
        try:
            while proc.poll() is None:
                remaining = deadline - monotonic()
                if remaining <= 0:
                    raise subprocess.TimeoutExpired(command, timeout)
                if stopping.is_set():
                    raise InterruptedError("Browser checks interrupted")
                sleep(min(remaining, 0.1))
        except (InterruptedError, subprocess.TimeoutExpired):
            if stop_library_browser is not None:
                # Give the child's editor a chance to close before escalation.
                # The supervisor owns the schema even if its child gets stuck.
                stop_library_browser()
            else:
                proc.send_signal(signal.SIGINT)
            try:
                proc.wait(timeout=grace)
            except subprocess.TimeoutExpired:
                pass
            raise
        if proc.returncode:
            raise subprocess.CalledProcessError(proc.returncode, command)
    finally:
        stop_group(proc)


def run_smoke(script, preserving, test_database_url, output_lock, stopping):
    if stopping.is_set():
        return
    started = monotonic()
    with output_lock:
        print(f"RUN {script}", flush=True)
    with tempfile.TemporaryFile(mode="w+", encoding="utf-8", errors="replace") as output:
        passed = False
        try:
            with ExitStack() as stack:
                # Keep browser state and the server's openings, previews, and
                # undo stack private to this scenario.
                profile = stack.enter_context(tempfile.TemporaryDirectory(prefix="rocx-web-test-", dir=Path.home()))
                driver, stop_browser = stack.enter_context(webdriver(profile, output, stopping))
                command = [sys.executable, "-u", Path(__file__).with_name(script)]
                env = os.environ.copy()
                if script in LIBRARY_SMOKES:
                    scoped, schema = stack.enter_context(owned_library(test_database_url))
                    env["ROCX_TEST_DATABASE_URL"] = scoped
                    env[MANAGED_SCHEMA_ENV] = schema
                    env["ROCX_LANGUAGETOOL_URL"] = ""
                else:
                    command.append(stack.enter_context(editor_server()))
                command.extend(("--driver", driver))
                if preserving and script == LANGUAGE_SMOKE:
                    command.append("--preserving")
                run_child(command, env, output, stopping,
                          stop_library_browser=stop_browser if script in LIBRARY_SMOKES else None)
            passed = True
        finally:
            with output_lock:
                status = "PASS" if passed else "FAIL"
                print(f"--- {script}: {status} ({monotonic() - started:.2f}s) ---", flush=True)
                output.seek(0)
                shutil.copyfileobj(output, sys.stdout)
                sys.stdout.flush()


def run_suite(scripts, *, preserving, test_database_url, jobs, stopping):
    output_lock = Lock()
    if jobs == 1 or len(scripts) == 1:
        for script in scripts:
            run_smoke(script, preserving, test_database_url, output_lock, stopping)
        return
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        scripts = iter(scripts)

        def submit_batch(count):
            return {pool.submit(run_smoke, script, preserving, test_database_url, output_lock, stopping)
                    for script in islice(scripts, count)}

        pending = submit_batch(jobs)
        while pending:
            finished, pending = wait(pending, return_when=FIRST_COMPLETED)
            for completed in finished:
                completed.result()
            # On failure, let active scenarios finish and print output, but
            # don't start any more work. They still see signals during join.
            if not stopping.is_set():
                pending.update(submit_batch(len(finished)))


def main(argv=None, *, stopping=None):
    stopping = stopping if stopping is not None else StopRequest()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--core", action="store_true",
                        help="also check native DOCX edits and PostgreSQL save/reopen")
    parser.add_argument("--only", action="append", metavar="SCRIPT", help="run only this enabled smoke script (repeatable)")
    parser.add_argument("--jobs", type=int, choices=(1, 2), default=1,
                        help="maximum concurrent isolated scenarios (default: 1)")
    args = parser.parse_args(argv)
    scripts = TEXT_SMOKES + (CORE_SMOKES if args.core else ())
    if args.only:
        for script in args.only:
            if script not in scripts:
                parser.error(f"unknown or disabled smoke: {script}")
        scripts = list(dict.fromkeys(args.only))
    library_requested = any(script in scripts for script in LIBRARY_SMOKES)
    test_database_url = os.environ.get("ROCX_TEST_DATABASE_URL", "").strip()
    if library_requested and not test_database_url:
        parser.error("Library smokes require ROCX_TEST_DATABASE_URL for an isolated PostgreSQL test library.")
    if args.core and any(script == LANGUAGE_SMOKE or script in CORE_SMOKES for script in scripts):
        if not os.environ.get("ROCX_TEST_NATIVE_EDITOR"):
            from rocx.editor import ImportedDocument  # noqa: F401 (fail before starting processes)
    if not (ASSETS / "index.html").is_file():
        raise SystemExit("Build javascript/editor-demo with npm ci and npm run build first.")
    if not shutil.which("geckodriver"):
        raise SystemExit("geckodriver and Firefox are required.")
    # Run the editor servers without storage or a live provider. Only each
    # library smoke's own subprocess receives its fixture's database URL.
    for key in ("ROCX_AI_BASE_URL", "ROCX_AI_API_KEY", "ROCX_AI_MODEL", "ROCX_DATABASE_URL"):
        os.environ.pop(key, None)
    os.environ.pop("ROCX_TEST_DATABASE_URL", None)
    os.environ.pop(MANAGED_SCHEMA_ENV, None)
    snap = Path("/snap/firefox/current/usr/lib/firefox/firefox")
    if snap.is_file():
        os.environ.setdefault("FIREFOX_BIN", str(snap.resolve()))
    with ExitStack() as stack:
        os.environ["ROCX_LANGUAGETOOL_URL"] = (
            stack.enter_context(proofreading_service(stopping)) if LANGUAGE_SMOKE in scripts else ""
        )
        run_suite(scripts, preserving=args.core, test_database_url=test_database_url,
                  jobs=args.jobs, stopping=stopping)


if __name__ == "__main__":
    stopping = StopRequest()
    for signum in (signal.SIGINT, signal.SIGTERM):
        signal.signal(signum, stopping.record)
    try:
        main(stopping=stopping)
    except (InterruptedError, subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        if not stopping.is_set():
            raise
        if not isinstance(error, InterruptedError):
            print(f"{type(error).__name__}: {error}", file=sys.stderr)
    if stopping.is_set():
        print(f"Browser checks interrupted ({signal.Signals(stopping.signum).name}).", file=sys.stderr)
        raise SystemExit(128 + stopping.signum)
