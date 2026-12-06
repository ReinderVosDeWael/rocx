"""Start the checkout's product editor for test-only browser journeys."""

from contextlib import contextmanager
import os
from pathlib import Path
import re
import subprocess


@contextmanager
def native_server(binary, *, port=0, env=None):
    root = Path(__file__).resolve().parents[1]
    command = [
        "node", root / "tools/run-editor-stack.mjs", "--editor-services", "--port", str(port),
        "--", Path(binary).resolve(), "--assets", root / "javascript/editor-demo/dist",
    ]
    environment = dict(os.environ if env is None else env)
    # These tests either provision a private service already, or need no Java.
    environment["ROCX_LANGUAGETOOL_URL"] = (
        environment.get("ROCX_LANGUAGETOOL_URL") or "http://127.0.0.1:1"
    )
    environment.pop("ROCX_EDITOR_SERVICES_URL", None)
    environment.pop("ROCX_EDITOR_SERVICES_TOKEN", None)
    with subprocess.Popen(command, env=environment, stdout=subprocess.PIPE, text=True) as child:
        try:
            for line in child.stdout:
                match = re.match(r"Open (http://127\.0\.0\.1:(\d+))/", line)
                if match:
                    yield match[1], int(match[2])
                    return
            raise RuntimeError("The native editor did not announce its loopback address")
        finally:
            child.terminate()
            child.wait(timeout=10)
