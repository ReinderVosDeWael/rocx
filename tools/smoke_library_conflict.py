"""Exercise a stale library save in two real Firefox tabs and recover both edits.

Start geckodriver and pass its port or URL as --driver. This test starts
its own editor process with an isolated PostgreSQL library from
ROCX_TEST_DATABASE_URL, regardless of base_url.
"""

import argparse
from hashlib import sha256
from pathlib import Path
import tempfile

from docx import Document
from smoke_core_review import (
    DUPLICATE, UPDATED, review_and_download, review_rows, wait_for_control, write_fixture,
)
from smoke_editor_demo import ELEMENT, Firefox, downloaded_docx, request_json, wait_for
from smoke_library_editor import (
    library_status, listed_revisions, restore_version, save, server, show_saved_history, wait_for_library_message,
)

if __package__:
    from .pg_test_library import temporary_library
else:
    from pg_test_library import temporary_library


def reopen(browser, base, document, row):
    browser.command("/url", "POST", {"url": base})
    wait_for_control(browser, "#library-list")
    browser.click("#library-list")
    entry = f'[data-library-document="{document}"]'
    wait_for_control(browser, entry)
    browser.click(entry)

    def opened_rows():
        rows = review_rows(browser)
        return rows if row in rows else None

    return wait_for(opened_rows, f"saved revision with {row!r} reopened")


def take_download(path):
    data = path.read_bytes()
    path.unlink()  # Shared by both tabs; wait for exactly one completed download each time.
    return data


def download(browser, downloads):
    wait_for_control(browser, "#core-download")
    browser.click("#core-download")
    return take_download(wait_for(lambda: downloaded_docx(downloads), "completed native DOCX download"))


def edit(browser, downloads, replacement):
    output = review_and_download(browser, downloads, UPDATED, "new", replacement)
    assert Document(output).paragraphs[2].text == f"🌱 {replacement}"
    return take_download(output)


def smoke(browser, base, source, downloads):
    def heads():
        return request_json(base + "/api/library/list", "POST", {})["documents"]

    # Seed a revision distinguishable from both the uploaded original and both edits.
    browser.command("/url", "POST", {"url": base})
    wait_for_control(browser, "#core-open")
    picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
    browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
    wait_for_control(browser, "#download-original")
    browser.click("#core-open")
    wait_for(lambda: review_rows(browser).count(DUPLICATE) == 2, "uploaded source rows")
    seed = take_download(review_and_download(browser, downloads, DUPLICATE, "old", "new"))
    save(browser)
    baseline, = heads()
    assert baseline["sha256"] == sha256(seed).hexdigest()
    document = baseline["document"]

    first = browser.command("/window")
    second = browser.command("/window/new", "POST", {"type": "tab"})["handle"]

    def switch(handle):
        browser.command("/window", "POST", {"handle": handle})

    switch(first)
    baseline_rows = reopen(browser, base, document, UPDATED)
    switch(second)
    assert reopen(browser, base, document, UPDATED) == baseline_rows

    # Stage both competing changes before either tab advances the durable head.
    loser = edit(browser, downloads, "second")
    loser_rows = review_rows(browser)
    switch(first)
    winner = edit(browser, downloads, "first")
    winner_rows = review_rows(browser)
    assert heads() == [baseline], "Accepted local edits changed the durable head before Save"
    save(browser)
    committed, = heads()
    assert committed["document"] == document and committed["revision"] != baseline["revision"]
    assert committed["sha256"] == sha256(winner).hexdigest(), "First save did not persist its exact bytes"

    switch(second)
    wait_for_control(browser, "#library-save")
    browser.click("#library-save")
    wait_for(lambda: "save conflict" in library_status(browser).lower(), "visible stale-save conflict")
    assert review_rows(browser) == loser_rows, "Conflict replaced the losing tab's local edit"
    assert download(browser, downloads) == loser, "Conflict changed the downloadable local DOCX"
    assert heads() == [committed], "Losing save changed the durable head"

    switch(first)
    assert reopen(browser, base, document, "🌱 first") == winner_rows, "Reopening did not return the winning edit"
    assert download(browser, downloads) == winner, "Reopening changed the winning DOCX bytes"
    versions = [committed["revision"], baseline["revision"]]
    show_saved_history(browser, document)
    wait_for(lambda: listed_revisions(browser) == versions, "first tab loaded saved versions")
    switch(second)
    show_saved_history(browser, document)
    wait_for(lambda: listed_revisions(browser) == versions, "second tab loaded the same saved versions")

    switch(first)
    restore_version(browser, baseline["revision"])
    wait_for_library_message(browser, "Version 1 restored as a new saved version.")
    restored, = heads()
    assert restored["revision"] not in versions and restored["sha256"] == sha256(seed).hexdigest()
    assert download(browser, downloads) == winner, "Restore replaced the first tab's open DOCX"

    switch(second)
    assert listed_revisions(browser) == versions, "Second tab did not retain its stale history snapshot"
    restore_version(browser, baseline["revision"])
    wait_for_library_message(browser, "Restore conflict.")
    assert listed_revisions(browser) == [restored["revision"], *versions]
    assert heads() == [restored]
    assert review_rows(browser) == loser_rows and download(browser, downloads) == loser
    print("PASS: Firefox rejected stale save and restore, preserved local edits, and refreshed the losing tab's history")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base_url", nargs="?", help="unused; this test owns its server")
    parser.add_argument("--driver", default="4444", help="local geckodriver port or WebDriver URL")
    args = parser.parse_args()
    driver = f"http://127.0.0.1:{args.driver}" if args.driver.isdecimal() else args.driver

    # Snap Firefox needs a non-hidden HOME path for uploads and downloads.
    with (
        temporary_library() as database_url,
        tempfile.TemporaryDirectory(prefix="rocx-library-conflict-", dir=Path.home()) as tmp,
        server(database_url) as (base, _),
    ):
        root = Path(tmp)
        source, downloads = root / "Report.docx", root / "downloads"
        downloads.mkdir()
        write_fixture(source, Document)
        browser = Firefox(driver, downloads)
        try:
            smoke(browser, base, source, downloads)
        finally:
            browser.command("", "DELETE")


if __name__ == "__main__":
    main()
