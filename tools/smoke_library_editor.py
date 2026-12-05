"""Save a reviewed DOCX in Firefox, restart the server, and recover both files.

Uses a temporary library and its own editor process; never writes to the
developer's actual library. Start geckodriver and run this script with
--driver URL, or use just check-editor.
"""

import argparse
from contextlib import contextmanager
from hashlib import sha256
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from docx import Document
from smoke_core_review import (
    DUPLICATE, UPDATED, assert_preserved, review_and_download, review_rows,
    wait_for_control, write_fixture,
)
from smoke_editor_demo import ELEMENT, Firefox, downloaded_docx, request_json, wait_for


@contextmanager
def server(library, port=0):
    env = {**os.environ, "ROCX_LIBRARY_PATH": str(library)}
    with subprocess.Popen(
        [sys.executable, Path(__file__).with_name("serve_editor_demo.py"), "--port", str(port)],
        env=env, stdout=subprocess.PIPE, text=True,
    ) as proc:
        try:
            address = re.search(r"http://127\.0\.0\.1:(\d+)", proc.stdout.readline())
            if not address:
                raise AssertionError("Library smoke server did not start")
            yield address[0], int(address[1])
        finally:
            proc.terminate()
            proc.wait(timeout=10)


def smoke(driver):
    with tempfile.TemporaryDirectory(prefix="rocx-library-test-", dir=Path.home()) as tmp:
        root = Path(tmp)
        db, source, downloads = root / "library.sqlite3", root / "Report.docx", root / "downloads"
        downloads.mkdir()
        write_fixture(source, Document)
        browser = Firefox(driver, downloads)
        try:
            with server(db) as (base, port):
                browser.command("/url", "POST", {"url": base})
                wait_for_control(browser, "#core-open")
                picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
                browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
                wait_for_control(browser, "#download-original")
                browser.click("#core-open")
                wait_for(lambda: review_rows(browser).count(DUPLICATE) == 2, "uploaded source rows")
                file = review_and_download(browser, downloads, DUPLICATE, "old", "new")
                digest = sha256(file.read_bytes()).hexdigest()
                file.unlink()
                wait_for_control(browser, "#library-save")
                browser.click("#library-save")
                entries = wait_for(lambda: request_json(base + "/api/library/list", "POST", {})["documents"],
                                   "server has committed saved document")
                assert len(entries) == 1 and entries[0]["sha256"] == digest
                doc_id = entries[0]["document"]
            with server(db, port) as (base, _):
                browser.command("/url", "POST", {"url": base})
                wait_for_control(browser, "#library-list")
                browser.click("#library-list")
                button = f'[data-library-document="{doc_id}"]'
                wait_for_control(browser, button)
                browser.click(button)
                wait_for(lambda: UPDATED in review_rows(browser), "reopened durable native revision")
                wait_for_control(browser, "#core-download")
                browser.click("#core-download")
                file = wait_for(lambda: downloaded_docx(downloads), "recovered DOCX")
                assert sha256(file.read_bytes()).hexdigest() == digest
                assert_preserved(source, file, Document, generated=False)
                file.unlink()
                wait_for_control(browser, "#download-original")
                browser.click("#download-original")
                original = wait_for(lambda: downloaded_docx(downloads), "recovered original")
                assert original.read_bytes() == source.read_bytes()
            print("PASS: saved DOCX and original recovered byte-for-byte after editor process restart")
        finally:
            browser.command("", "DELETE")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base_url", nargs="?", help="unused; this restart test owns its server")
    parser.add_argument("--driver", default="http://127.0.0.1:4444")
    smoke(parser.parse_args().driver)
