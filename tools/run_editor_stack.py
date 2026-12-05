"""Run the local DOCX editor and its optional LanguageTool service (POSIX)."""

import argparse
import os
import signal
import socket
import subprocess
import sys
import time
from pathlib import Path


TOOLS = Path(__file__).resolve().parent
LOOPBACK = "127.0.0.1"
LANGUAGE_URL = "ROCX_LANGUAGETOOL_URL"
SHUTDOWN_TIMEOUT = 3.0


def free_port(exclude):
    # Keep the first socket bound while retrying if it picked the editor port.
    with socket.socket() as sock:
        sock.bind((LOOPBACK, 0))
        port = sock.getsockname()[1]
        if port != exclude:
            return port
        with socket.socket() as retry:
            retry.bind((LOOPBACK, 0))
            return retry.getsockname()[1]


def start(script, *args, env):
    return subprocess.Popen(
        [sys.executable, str(TOOLS / script), *args],
        env=env,
        start_new_session=True,
    )


def signal_group(child, signum):
    try:
        os.killpg(child.pid, signum)
    except ProcessLookupError:
        return False
    return True


def stop_children(children, signum):
    # Signal all groups before waiting on any of them. LanguageTool's Python
    # wrapper may have Java descendants, including after the wrapper has exited.
    pending = [child for child in children if signal_group(child, signum)]
    deadline = time.monotonic() + SHUTDOWN_TIMEOUT
    while pending:
        for child in pending:
            child.poll()
        pending = [child for child in pending if signal_group(child, 0)]
        if not pending:
            break
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            for child in pending:
                signal_group(child, signal.SIGKILL)
            break
        time.sleep(min(0.05, remaining))
    for child in children:
        child.wait()


def supervise(editor_port, language_port, env):
    children = []
    stop_signal = None

    def request_stop(signum, _frame):
        # Record only: a signal may arrive while a child is being registered.
        nonlocal stop_signal
        if stop_signal is None:
            stop_signal = signum

    previous = {sig: signal.signal(sig, request_stop) for sig in (signal.SIGINT, signal.SIGTERM)}
    result = 1
    try:
        language = None
        if env.get(LANGUAGE_URL):
            print(f"LanguageTool: using {LANGUAGE_URL} override (not managed or probed).", flush=True)
        elif stop_signal is None:
            try:
                port = language_port or free_port(editor_port)
                env[LANGUAGE_URL] = f"http://{LOOPBACK}:{port}"
                print(f"LanguageTool: starting local service at {env[LANGUAGE_URL]}.", flush=True)
                language = start("languagetool_runtime.py", "serve", "--port", str(port), env=env)
                children.append(language)
            except OSError as error:
                print(f"LanguageTool: could not start ({error}); editing is still available.",
                      file=sys.stderr, flush=True)

        if stop_signal is None:
            print(f"Editor: starting on {LOOPBACK}:{editor_port or 'auto'}; "
                  "the server will print its URL when listening.", flush=True)
            editor = start("serve_editor_demo.py", "--port", str(editor_port), env=env)
            children.append(editor)
            while stop_signal is None:
                if language is not None and (code := language.poll()) is not None:
                    print(f"LanguageTool: local service exited (status {code}); "
                          "editing remains available.", file=sys.stderr, flush=True)
                    stop_children([language], signal.SIGTERM)
                    children.remove(language)
                    language = None
                try:
                    code = editor.wait(timeout=0.2)
                except subprocess.TimeoutExpired:
                    continue
                result = code if code >= 0 else 128 - code
                if result:
                    print(f"Editor: exited (status {code}).", file=sys.stderr, flush=True)
                break
    except OSError as error:
        print(f"Editor stack: {error}", file=sys.stderr, flush=True)
    finally:
        try:
            stop_children(children, stop_signal or signal.SIGTERM)
        finally:
            for sig, handler in previous.items():
                signal.signal(sig, handler)
    return 128 + stop_signal if stop_signal is not None else result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8000,
                        help="editor port (default: 8000; 0 selects a free port)")
    parser.add_argument("--languagetool-port", type=int, default=0,
                        help=f"local LanguageTool port (default: free port; ignored with {LANGUAGE_URL})")
    args = parser.parse_args(argv)
    if os.name != "posix":
        parser.error("the editor stack launcher requires POSIX")
    for value, option in ((args.port, "--port"), (args.languagetool_port, "--languagetool-port")):
        if not 0 <= value <= 65535:
            parser.error(f"{option} must be between 0 and 65535")
    env = os.environ.copy()
    if not env.get(LANGUAGE_URL) and args.port and args.port == args.languagetool_port:
        parser.error("--port and --languagetool-port must differ")
    try:
        from docx import Document  # noqa: F401
    except ImportError as error:
        parser.error(f"python-docx is required in {sys.executable!r}: {error}")
    return supervise(args.port, args.languagetool_port, env)


if __name__ == "__main__":
    sys.exit(main())
