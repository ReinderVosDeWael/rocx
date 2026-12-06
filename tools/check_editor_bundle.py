"""Check that an unpacked editor runs without Java and uses only its HTTP client."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
from urllib.error import HTTPError
from urllib.request import Request, urlopen


@contextmanager
def packaged_editor(root, service):
    # Restrict runtime PATH to only the commands the entrypoint needs.
    # check_deployed_runtime.py covers physical absence from the whole image.
    with tempfile.TemporaryDirectory() as bin_dir:
        for name in ("node", "dirname"):
            command = shutil.which(name)
            if not command:
                raise RuntimeError(f"{name} is required for package verification")
            (Path(bin_dir) / name).symlink_to(Path(command).resolve())
        env = {"PATH": bin_dir, "ROCX_LANGUAGETOOL_URL": service}
        with subprocess.Popen(
            [root / "start-editor", "--port", "0"], cwd=root.parent, env=env,
            stdout=subprocess.PIPE, text=True,
        ) as process:
            try:
                for line in process.stdout:
                    match = re.match(r"Open (http://127\.0\.0\.1:\d+)/", line)
                    if match:
                        yield match[1]
                        return
                raise RuntimeError("Packaged native editor did not start")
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
            assert {"rocx-editor/start-editor", "rocx-editor/bin/rocx-web",
                    "rocx-editor/tools/serve-editor-services.mjs"} <= set(names)
            assert not any(n.endswith((".jar", ".zip", ".py", ".whl", "languagetool-runtime.mjs")) for n in names)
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
    print("PASS: native editor archive starts without Python or Java on PATH")


if __name__ == "__main__":
    main()
