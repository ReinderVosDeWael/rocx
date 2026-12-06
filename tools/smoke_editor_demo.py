#!/usr/bin/env python3
"""Smoke-test a running editor demo in headless Firefox.

In one terminal: geckodriver --port 4444
In another: .venv/bin/python tools/smoke_editor_demo.py http://127.0.0.1:8000

Requires Firefox, geckodriver, and python-docx. Use --driver to override the
local WebDriver URL or FIREFOX_BIN to select the Firefox executable. Driver
and script must share the download directory on the local machine.
"""

import argparse
import json
import os
import tempfile
from pathlib import Path
from time import monotonic, sleep
from urllib.error import HTTPError
from urllib.request import Request, urlopen


ELEMENT = "element-6066-11e4-a52e-4f735466cecf"
CONTROL, END, ENTER = "\ue009", "\ue010", "\ue007"


def request_json(url, method="GET", payload=None):
    request = Request(
        url,
        data=None if payload is None else json.dumps(payload).encode(),
        headers={"Content-Type": "application/json"},
        method=method,
    )
    try:
        with urlopen(request, timeout=30) as response:
            return json.load(response)
    except HTTPError as error:
        raise RuntimeError(f"{method} {url}: {error.read().decode(errors='replace')}") from error


class Firefox:
    def __init__(self, driver, downloads):
        self.driver = driver.rstrip("/")
        options = {
            "args": ["-headless"],
            "prefs": {
                "browser.download.folderList": 2,
                "browser.download.dir": str(downloads),
                "browser.download.useDownloadDir": True,
                "browser.download.always_ask_before_handling_new_types": False,
                "browser.helperApps.neverAsk.saveToDisk": (
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                ),
            },
        }
        if binary := os.environ.get("FIREFOX_BIN"):
            options["binary"] = binary
        session = request_json(
            f"{self.driver}/session",
            "POST",
            {"capabilities": {"alwaysMatch": {
                "browserName": "firefox", "moz:firefoxOptions": options,
            }}},
        )
        self.session = session["value"]["sessionId"]

    def command(self, path, method="GET", payload=None):
        url = f"{self.driver}/session/{self.session}{path}"
        return request_json(url, method, payload)["value"]

    def evaluate(self, script):
        return self.command("/execute/sync", "POST", {"script": script, "args": []})

    def click(self, selector):
        element = self.command("/element", "POST", {"using": "css selector", "value": selector})
        self.command(f"/element/{element[ELEMENT]}/click", "POST", {})

    def keys(self, text, modifier=None):
        actions = []
        if modifier:
            actions.append({"type": "keyDown", "value": modifier})
        for key in text:
            actions.extend([{"type": "keyDown", "value": key}, {"type": "keyUp", "value": key}])
        if modifier:
            actions.append({"type": "keyUp", "value": modifier})
        self.command("/actions", "POST", {"actions": [
            {"type": "key", "id": "keyboard", "actions": actions},
        ]})


def wait_for(check, label):
    deadline = monotonic() + 10
    while monotonic() < deadline:
        if result := check():
            return result
        sleep(0.05)
    raise AssertionError(f"Timed out: {label}")


def wait_for_file_action(browser, selector):
    # Wait on command availability without opening the menu or disturbing
    # selection/focus. Invoking it still requires the real File interaction.
    wait_for(lambda: browser.evaluate(f"""
        const item = document.querySelector({selector!r});
        return item?.matches('#writer-file-menu [role=menuitem]') &&
            item.getAttribute('aria-disabled') !== 'true';
    """), f"{selector} available in File")


def file_action(browser, selector):
    wait_for_file_action(browser, selector)
    if browser.evaluate("return document.querySelector('#writer-file-menu').hidden"):
        browser.click("#writer-file")
    browser.click(selector)


def writer_group(browser, panel, label):
    """Reveal a Writer group by its visible button when not displayed inline."""
    trigger = f'{panel} .writer-group:has(> [role=group][aria-label="{label}"]) > .writer-group-trigger'
    needs_open = browser.evaluate(f"""
        const trigger = document.querySelector({trigger!r});
        if (!trigger) throw new Error('Missing Writer group trigger: ' + {label!r});
        return !!trigger.getClientRects().length && trigger.getAttribute('aria-expanded') === 'false';
    """)
    if needs_open:
        browser.click(trigger)


def normalized(text):
    return " ".join(text.split())


def downloaded_docx(directory):
    files = list(directory.iterdir())
    if not any(file.suffix == ".part" for file in files):
        documents = [file for file in files if file.suffix.lower() == ".docx" and file.stat().st_size]
        if len(documents) == 1:
            return documents[0]
    return None


def smoke(browser, base, downloads, open_docx):
    sample = request_json(f"{base}/api/sample")
    title, paragraphs = sample["title"], sample["paragraphs"]
    assert title and paragraphs and paragraphs[-1], "Expected a nonempty proposal sample"
    browser.command("/url", "POST", {"url": f"{base}/"})

    def page_text():
        return browser.evaluate("""
            const page = document.querySelector("#page");
            return page?.isContentEditable ? page.innerText : "";
        """)

    def expect_text(expected, label):
        wait_for(lambda: normalized(page_text()) == normalized(" ".join(expected)), label)

    expect_text(paragraphs, "sample proposal in editable page")
    assert browser.evaluate('return document.querySelector("#title")?.value;') == title

    browser.click("#page")
    browser.keys(END, CONTROL)
    suffix = " Updated by browser smoke."
    revised = [*paragraphs[:-1], paragraphs[-1] + suffix]
    browser.keys(suffix)
    expect_text(revised, "typed text appended to final paragraph")
    browser.keys("z", CONTROL)
    expect_text(paragraphs, "Ctrl+Z restores original text")
    browser.keys("y", CONTROL)
    expect_text(revised, "Ctrl+Y restores typed text")

    browser.keys(END, CONTROL)
    browser.keys(ENTER)
    added = "Next steps: review the revised proposal."
    browser.keys(added)
    expected = [*revised, added]
    expect_text(expected, "typed text after Enter")
    assert page_text().splitlines()[-1] == added, "Enter did not put the new text on its own line"

    file_action(browser, "#download")
    path = wait_for(lambda: downloaded_docx(downloads), "completed browser DOCX download")
    actual = [paragraph.text for paragraph in open_docx(path).paragraphs]
    # The title may be a leading body paragraph rather than stored outside it.
    if actual and actual[0] == title and actual[1:] == expected:
        actual = actual[1:]
    assert actual == expected, f"Downloaded DOCX paragraphs: {actual!r}; expected {expected!r}"
    # Undo to the opening baseline, then open a different real file. A sticky
    # dirty flag would trigger confirm and prevent the replacement.
    browser.command("/url", "POST", {"url": f"{base}/"})
    expect_text(paragraphs, "sample reloaded")
    browser.click("#page")
    browser.keys(END, CONTROL)
    browser.keys("x")
    browser.keys("z", CONTROL)
    expect_text(paragraphs, "undo returns to original text")
    other = open_docx()
    other.core_properties.author = "Editor smoke"
    other.add_heading("Imported heading", level=1)
    other.add_paragraph().add_run("Imported body").bold = True
    with tempfile.TemporaryDirectory(dir=downloads.parent) as folder:
        other_path = Path(folder) / "Meeting.docx"
        other.save(other_path)
        picker = browser.command("/element", "POST", {"using":"css selector","value":"input[type=file]"})
        browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(other_path)})
        expect_text(["Imported heading", "Imported body"], "open formatted file without overwrite dialog")
        assert browser.evaluate('return document.querySelector("#title").value') == "Meeting"
        # The editable copy has no bold styling. Recovery must still return
        # the exact imported package after editing that copy.
        path.unlink()
        browser.click("#page")
        browser.keys(END, CONTROL)
        browser.keys(" revised")
        file_action(browser, "#download-original")
        original = wait_for(lambda: downloaded_docx(downloads), "original DOCX download")
        assert original.read_bytes() == other_path.read_bytes(), "original package was rewritten"
    print(f"PASS: loaded proposal, typed, undid/redid, inserted paragraph, reopened {path.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base_url", help="running editor demo URL")
    parser.add_argument("--driver", default="http://127.0.0.1:4444", help="geckodriver URL")
    args = parser.parse_args()
    try:
        from docx import Document
    except ImportError:
        parser.error("python-docx is required; use the repository's Python environment")

    # Snap Firefox cannot see the host's /tmp; a non-hidden HOME path works.
    with tempfile.TemporaryDirectory(prefix="rocx-editor-download-", dir=Path.home()) as scratch:
        downloads = Path(scratch)
        browser = Firefox(args.driver, downloads)
        try:
            smoke(browser, args.base_url.rstrip("/"), downloads, Document)
        finally:
            browser.command("", "DELETE")


if __name__ == "__main__":
    main()
