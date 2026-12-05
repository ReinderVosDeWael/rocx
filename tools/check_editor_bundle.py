"""Check that an unpacked editor runs without Java and uses only its HTTP client."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
from urllib.error import HTTPError
from urllib.request import Request, urlopen


@contextmanager
def packaged_editor(root, service):
    # No JVM or subprocess-based checker is available to the editor.
    env = {**os.environ, "PATH": "", "ROCX_LANGUAGETOOL_URL": service}
    # This check needs neither a saved-document library nor a live AI provider.
    for key in ("PYTHONPATH", "ROCX_AI_BASE_URL", "ROCX_AI_MODEL", "ROCX_AI_API_KEY",
                "ROCX_DATABASE_URL", "ROCX_TEST_DATABASE_URL"):
        env.pop(key, None)
    with subprocess.Popen(
        [sys.executable, "-B", "tools/serve_editor_demo.py", "--port", "0"],
        cwd=root, env=env, stdout=subprocess.PIPE, text=True,
    ) as process:
        try:
            match = re.search(r"http://127\.0\.0\.1:\d+", process.stdout.readline())
            if not match:
                raise RuntimeError("Packaged editor did not start")
            yield match[0]
        finally:
            process.terminate()
            process.wait(timeout=10)


def check(base):
    req = Request(base + "/api/language/check",
                  data=json.dumps({"text": "I definately agree.", "language": "en-US"}).encode(),
                  headers={"Content-Type": "application/json"})
    with urlopen(req, timeout=45) as response:
        return json.load(response)


def main():
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--service", help="running private LanguageTool base URL for positive integration")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        with tarfile.open(args.archive) as tar:
            names = tar.getnames()
            assert "rocx-editor/tools/language_client.py" in names
            assert not any(n.endswith((".jar", ".zip", "languagetool_runtime.py")) for n in names)
            tar.extractall(directory, filter="data")
        root = Path(directory) / "rocx-editor"
        with packaged_editor(root, "http://127.0.0.1:1") as base:
            with urlopen(base + "/api/sample", timeout=5) as response:
                assert json.load(response)["paragraphs"]
            try:
                check(base)
            except HTTPError as error:
                assert error.code == 503, error.code
            else:
                raise AssertionError("A missing LanguageTool service must not produce diagnostics")
        if args.service:
            with packaged_editor(root, args.service) as base:
                assert any("definitely" in m["replacements"] for m in check(base)["matches"])
    print("PASS: editor artifact contains no LanguageTool runtime and starts without Java")


if __name__ == "__main__":
    main()
