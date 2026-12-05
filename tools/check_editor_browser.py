"""Run the built local editor and its Firefox checks on disposable ports."""

from contextlib import ExitStack, contextmanager
import argparse
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
from threading import Thread
from time import monotonic, sleep
from urllib.error import URLError
from urllib.request import urlopen

if __package__:
    from .serve_editor_demo import ASSETS, make_server
else:
    from serve_editor_demo import ASSETS, make_server


LIBRARY_SMOKES = ("smoke_library_editor.py", "smoke_library_conflict.py")


@contextmanager
def proofreading_service():
    # Never send fixture text to a developer's configured endpoint. Exercise
    # the actual service boundary, on a fresh port, with the release runtime.
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    url = f"http://127.0.0.1:{port}"
    helper = Path(__file__).with_name("languagetool_runtime.py")
    with subprocess.Popen([sys.executable, helper, "serve", "--port", str(port)]) as proc:
        try:
            deadline = monotonic() + 90
            while proc.poll() is None and monotonic() < deadline:
                try:
                    with urlopen(f"{url}/v2/languages", timeout=2):
                        break
                except (OSError, URLError):
                    sleep(0.2)
            else:
                raise RuntimeError("LanguageTool service did not become ready")
            yield url
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=6)
            except subprocess.TimeoutExpired:
                proc.kill()


@contextmanager
def webdriver(profile):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    url = f"http://127.0.0.1:{port}"
    with subprocess.Popen(["geckodriver", "--profile-root", profile, "--port", str(port)]) as proc:
        try:
            deadline = monotonic() + 15
            while proc.poll() is None and monotonic() < deadline:
                try:
                    with urlopen(f"{url}/status", timeout=1):
                        break
                except URLError:
                    sleep(0.1)
            else:
                raise RuntimeError("geckodriver did not start")
            yield url
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--core", action="store_true",
                        help="also check native DOCX edits and PostgreSQL save/reopen")
    parser.add_argument("--only", action="append", metavar="SCRIPT", help="run only this enabled smoke script (repeatable)")
    args = parser.parse_args()
    scripts = ["smoke_editor_demo.py", "smoke_rewrite_demo.py", "smoke_workspace_tools.py",
               "smoke_text_editing_tools.py", "smoke_language_editor.py"]
    if args.core:
        scripts.extend(["smoke_core_review.py", "smoke_format_editor.py", "smoke_paragraph_editor.py",
                        "smoke_direct_write.py", *LIBRARY_SMOKES])
    if args.only:
        for script in args.only:
            if script not in scripts:
                parser.error(f"unknown or disabled smoke: {script}")
        scripts = list(dict.fromkeys(args.only))
    library_requested = any(script in scripts for script in LIBRARY_SMOKES)
    if library_requested and not os.environ.get("ROCX_TEST_DATABASE_URL", "").strip():
        parser.error("Library smokes require ROCX_TEST_DATABASE_URL for an isolated PostgreSQL test library.")
    if args.core:
        from rocx.editor import ImportedDocument  # noqa: F401 (fail before starting processes)
    if not (ASSETS / "index.html").is_file():
        raise SystemExit("Build javascript/editor-demo with npm ci and npm run build first.")
    if not shutil.which("geckodriver"):
        raise SystemExit("geckodriver and Firefox are required.")
    # Run the shared server without storage or a live provider. Only each
    # library smoke's own subprocess receives its fixture's database URL.
    for key in ("ROCX_AI_BASE_URL", "ROCX_AI_API_KEY", "ROCX_AI_MODEL", "ROCX_DATABASE_URL"):
        os.environ.pop(key, None)
    snap = Path("/snap/firefox/current/usr/lib/firefox/firefox")
    if snap.is_file():
        os.environ.setdefault("FIREFOX_BIN", str(snap.resolve()))
    with ExitStack() as stack:
        if "smoke_language_editor.py" in scripts:
            os.environ["ROCX_LANGUAGETOOL_URL"] = stack.enter_context(proofreading_service())
        profile = stack.enter_context(tempfile.TemporaryDirectory(prefix="rocx-web-test-", dir=Path.home()))
        driver = stack.enter_context(webdriver(profile))
        server = stack.enter_context(make_server(0))
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        stack.callback(thread.join)
        stack.callback(server.shutdown)
        for script in scripts:
            command = [sys.executable, Path(__file__).with_name(script),
                       f"http://127.0.0.1:{server.server_port}", "--driver", driver]
            if args.core and script == "smoke_language_editor.py":
                command.append("--preserving")
            subprocess.run(command, check=True, timeout=180)


if __name__ == "__main__":
    main()
