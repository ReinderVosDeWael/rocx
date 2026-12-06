#!/usr/bin/env python3
"""Smoke-test source-preserving DOCX formatting in headless Firefox.

Start the compiled editor demo with the native rocx Python binding available,
and geckodriver on port 4444. Then run:
    .venv/bin/python tools/smoke_format_editor.py http://127.0.0.1:8000

Requires Firefox, geckodriver, and python-docx. No live provider is needed.
"""

import argparse
from io import BytesIO
from pathlib import Path
import tempfile
from zipfile import ZipFile

from smoke_core_review import MAIN, review_rows, wait_for_control
from smoke_editor_demo import CONTROL, ELEMENT, Firefox, downloaded_docx, file_action, wait_for, writer_group


PHRASE = "the pilot"
BODY = f"Schedule {PHRASE} for next week."
NEIGHBOR = "Keep the neighboring paragraph"
HEADER = "Keep the header"
ROW = "#core-rows [data-core-row]"


def write_fixture(path, document):
    fixture = document()
    # Make the test for direct formatting independent of inherited weight.
    fixture.styles["Heading 2"].font.bold = False
    fixture.add_paragraph(BODY)
    fixture.add_paragraph(style="Subtitle").add_run(NEIGHBOR).bold = True
    fixture.sections[0].header.paragraphs[0].text = HEADER
    fixture.save(path)


def select_phrase(browser):
    # Move keyboard focus off the toolbar. Select text by DOM position so
    # the same test works before and after the paragraph acquires styled runs.
    browser.click(ROW)
    selected = browser.command("/execute/sync", "POST", {
        "args": [ROW, BODY, PHRASE],
        "script": """
            const [selector, body, phrase] = arguments;
            const row = Array.from(document.querySelectorAll(selector))
                .find(element => element.textContent === body);
            if (!row) return null;
            let start = body.indexOf(phrase), end = start + phrase.length;
            const nodes = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
            const range = new Range();
            let started = false;
            while (nodes.nextNode()) {
                const node = nodes.currentNode;
                if (!started && start < node.length) {
                    range.setStart(node, start);
                    started = true;
                }
                if (started && end <= node.length) {
                    range.setEnd(node, end);
                    const selection = window.getSelection();
                    selection.removeAllRanges();
                    selection.addRange(range);
                    return selection.toString();
                }
                start -= node.length;
                end -= node.length;
            }
            return null;
        """,
    })
    assert selected == PHRASE, f"Expected to select {PHRASE!r}, got {selected!r}"


def wait_for_mark(browser, selector, active):
    pressed = "true" if active else "false"
    wait_for(
        lambda: browser.evaluate(
            f"return document.querySelector({selector!r})?.getAttribute('aria-pressed') === {pressed!r};"
        ),
        f"{selector} reports aria-pressed={pressed} for the selected phrase",
    )


def download(browser, downloads):
    file_action(browser, "#core-download")
    output = wait_for(lambda: downloaded_docx(downloads), "completed formatted DOCX download")
    data = output.read_bytes()
    output.unlink()
    return data


def package_parts(data):
    with ZipFile(BytesIO(data)) as package:
        return {name: package.read(name) for name in package.namelist()}


def assert_format(data, original_parts, document, *, bold, italic):
    edited = document(BytesIO(data))
    assert [p.text for p in edited.paragraphs] == [BODY, NEIGHBOR]
    target, neighbor = edited.paragraphs
    assert target.style.name == "Heading 2", f"Unexpected paragraph style: {target.style.name}"
    assert neighbor.style.name == "Subtitle"
    assert [(run.bold, run.italic) for run in neighbor.runs] == [(True, None)]
    assert edited.sections[0].header.paragraphs[0].text == HEADER

    # Check styles on every character, without prescribing how runs are split.
    start = BODY.index(PHRASE)
    end = start + len(PHRASE)
    actual = [(run.bold, run.italic) for run in target.runs for _ in run.text]
    assert len(actual) == len(BODY)
    assert all(pair == (None, None) for pair in actual[:start] + actual[end:]), (
        f"Unexpected direct formatting outside {PHRASE!r}: {actual}"
    )
    assert all((b is True, i is True) == (bold, italic) for b, i in actual[start:end]), (
        f"Unexpected direct formatting inside {PHRASE!r}: {actual[start:end]}"
    )

    parts = package_parts(data)
    assert parts.keys() == original_parts.keys(), "DOCX package members changed"
    for name in original_parts.keys() - {MAIN}:
        assert parts[name] == original_parts[name], f"Unexpected change to {name}"
    return parts


def smoke(browser, base, source, downloads, document):
    write_fixture(source, document)
    original = source.read_bytes()
    original_parts = package_parts(original)
    browser.command("/url", "POST", {"url": f"{base}/"})
    wait_for(
        lambda: browser.evaluate('return document.querySelector("#page")?.isContentEditable;'),
        "sample loaded",
    )
    picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
    browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
    wait_for_control(browser, "#core-open")
    browser.click("#core-open")
    wait_for(lambda: review_rows(browser) == [BODY, NEIGHBOR], "fixture rows in preserving mode")

    select_phrase(browser)
    writer_group(browser, "#docx-home-panel", "Styles")
    wait_for_control(browser, "#fmt-style")
    browser.click('#fmt-style option[value="Heading2"]')
    assert_format(download(browser, downloads), original_parts, document, bold=False, italic=False)

    select_phrase(browser)
    writer_group(browser, "#docx-home-panel", "Font")
    wait_for_control(browser, "#fmt-bold")
    wait_for_mark(browser, "#fmt-bold", False)
    browser.click("#fmt-bold")
    assert_format(download(browser, downloads), original_parts, document, bold=True, italic=False)

    select_phrase(browser)
    writer_group(browser, "#docx-home-panel", "Font")
    wait_for_control(browser, "#fmt-italic")
    wait_for_mark(browser, "#fmt-bold", True)
    wait_for_mark(browser, "#fmt-italic", False)
    browser.keys("i", CONTROL)
    italic = assert_format(download(browser, downloads), original_parts, document, bold=True, italic=True)

    select_phrase(browser)
    writer_group(browser, "#docx-home-panel", "Font")
    wait_for_control(browser, "#fmt-bold")
    wait_for_mark(browser, "#fmt-italic", True)
    browser.click("#fmt-bold")
    assert_format(download(browser, downloads), original_parts, document, bold=False, italic=True)

    wait_for_control(browser, "#fmt-undo")
    browser.click("#fmt-undo")
    restored = package_parts(download(browser, downloads))
    assert restored == italic, "Formatting undo did not restore the previous DOCX payloads"

    assert source.read_bytes() == original, "Source file changed during formatting"
    print("PASS: Heading 2, scoped bold and Ctrl+I, toggle, exact undo, and unchanged DOCX parts")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base_url", help="running editor demo URL")
    parser.add_argument("--driver", default="http://127.0.0.1:4444", help="geckodriver URL")
    args = parser.parse_args()
    try:
        from docx import Document
    except ImportError:
        parser.error("python-docx is required; use the repository's Python environment")

    # Snap Firefox needs a non-hidden HOME path for uploads and downloads.
    with tempfile.TemporaryDirectory(prefix="rocx-format-editor-", dir=Path.home()) as scratch:
        root = Path(scratch)
        downloads = root / "downloads"
        downloads.mkdir()
        browser = Firefox(args.driver, downloads)
        try:
            smoke(browser, args.base_url.rstrip("/"), root / "Formatting fixture.docx", downloads, Document)
        finally:
            browser.command("", "DELETE")


if __name__ == "__main__":
    main()
