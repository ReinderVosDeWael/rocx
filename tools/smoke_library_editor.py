"""List and restore saved DOCX versions in Firefox across server restarts.

Requires ROCX_TEST_DATABASE_URL for an isolated PostgreSQL test library.
Uses its own editor process; never writes to the developer's actual library.
Start geckodriver and run with --driver URL, or use just check-editor.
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
from smoke_editor_demo import ELEMENT, Firefox, downloaded_docx, file_action, request_json, wait_for, wait_for_file_action

if __package__:
    from .editor_test_process import native_server
    from .pg_test_library import temporary_library
else:
    from editor_test_process import native_server
    from pg_test_library import temporary_library


@contextmanager
def server(database_url, port=0):
    env = {**os.environ, "ROCX_DATABASE_URL": database_url}
    env.pop("ROCX_TEST_DATABASE_URL", None)
    if binary := env.get("ROCX_TEST_NATIVE_EDITOR"):
        with native_server(binary, port=port, env=env) as address:
            yield address
        return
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


def library_status(browser):
    return browser.evaluate("""
        const status = document.querySelector("#library-status");
        return status?.getClientRects().length ? status.innerText : "";
    """)


def save(browser):
    wait_for_control(browser, "#library-save")
    browser.click("#library-save")
    wait_for(lambda: "Saved to the document library." in library_status(browser), "visible save confirmation")


def show_saved_history(browser, document):
    file_action(browser, "#library-list")
    button = f'[data-library-history="{document}"]'
    wait_for_control(browser, button)
    browser.click(button)


def listed_revisions(browser):
    return browser.evaluate("""
        return [...document.querySelectorAll("#library-history [data-library-revision]")]
            .filter(item => item.getClientRects().length)
            .map(item => item.dataset.libraryRevision);
    """)


def restore_version(browser, revision, *, accept=True):
    button = f'[data-library-restore="{revision}"]'
    wait_for_control(browser, button)
    browser.click(button)
    assert "as a new saved version" in browser.command("/alert/text")
    browser.command("/alert/accept" if accept else "/alert/dismiss", "POST", {})


def wait_for_library_message(browser, text):
    wait_for(lambda: text in browser.evaluate('return document.querySelector("#library-recent [role=status]").innerText'),
             text)


def smoke(driver):
    with (
        temporary_library() as database_url,
        tempfile.TemporaryDirectory(prefix="rocx-library-test-", dir=Path.home()) as tmp,
    ):
        root = Path(tmp)
        source, downloads = root / "Report.docx", root / "downloads"
        downloads.mkdir()
        write_fixture(source, Document)
        browser = Firefox(driver, downloads)
        try:
            with server(database_url) as (base, port):
                browser.command("/url", "POST", {"url": base})
                wait_for_control(browser, "#core-open")
                picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
                browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
                wait_for_file_action(browser, "#download-original")
                browser.click("#core-open")
                wait_for(lambda: review_rows(browser).count(DUPLICATE) == 2, "uploaded source rows")
                file = review_and_download(browser, downloads, DUPLICATE, "old", "new")
                accepted = file.read_bytes()
                digest = sha256(accepted).hexdigest()
                file.unlink()
                assert "Not saved to the library." in library_status(browser)
                assert request_json(base + "/api/library/list", "POST", {})["documents"] == []
                save(browser)
                first, = request_json(base + "/api/library/list", "POST", {})["documents"]
                assert first["sha256"] == digest
                doc_id = first["document"]
                later = review_and_download(browser, downloads, UPDATED, "new", "later")
                later_digest = sha256(later.read_bytes()).hexdigest()
                later.unlink()
                save(browser)
                head, = request_json(base + "/api/library/list", "POST", {})["documents"]
                assert head["revision"] != first["revision"] and head["sha256"] == later_digest
            with server(database_url, port) as (base, _):
                browser.command("/url", "POST", {"url": base})
                show_saved_history(browser, doc_id)
                previous = [head["revision"], first["revision"]]
                wait_for(lambda: listed_revisions(browser) == previous, "durable versions newest-first after restart")
                assert "Version 2" in browser.evaluate('return document.querySelector("#library-history li").innerText')
                assert browser.evaluate("""
                    return document.querySelector("#library-history li strong").innerText;
                """) == "Current saved version"
                restore_version(browser, first["revision"], accept=False)
                assert request_json(base + "/api/library/list", "POST", {})["documents"] == [head]
                restore_version(browser, first["revision"])
                wait_for_library_message(browser, "Version 1 restored as a new saved version.")
                restored, = request_json(base + "/api/library/list", "POST", {})["documents"]
                assert restored["revision"] not in previous and restored["sha256"] == digest
                assert listed_revisions(browser) == [restored["revision"], *previous]
            with server(database_url, port) as (base, _):
                browser.command("/url", "POST", {"url": base})
                show_saved_history(browser, doc_id)
                wait_for(lambda: listed_revisions(browser) == [restored["revision"], *previous],
                         "restored head and both prior versions after restart")
                button = f'[data-library-document="{doc_id}"]'
                wait_for_control(browser, button)
                browser.click(button)
                wait_for(lambda: UPDATED in review_rows(browser), "reopened durable native revision")
                file_action(browser, "#core-download")
                file = wait_for(lambda: downloaded_docx(downloads), "recovered DOCX")
                assert file.read_bytes() == accepted
                assert_preserved(source, file, Document, generated=False)
                file.unlink()
                file_action(browser, "#download-original")
                original = wait_for(lambda: downloaded_docx(downloads), "recovered original")
                assert original.read_bytes() == source.read_bytes()
            print("PASS: Firefox listed durable versions, restored a fresh head, and recovered it and the original byte-for-byte after restart")
        finally:
            browser.command("", "DELETE")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base_url", nargs="?", help="unused; this restart test owns its server")
    parser.add_argument("--driver", default="http://127.0.0.1:4444")
    smoke(parser.parse_args().driver)
