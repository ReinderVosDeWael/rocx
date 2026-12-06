#!/usr/bin/env python3
"""Check the built editor's view tools with Firefox and the native DOCX binding.

With the demo server and geckodriver running:
    .venv/bin/python tools/smoke_workspace_tools.py http://127.0.0.1:8000 --driver http://127.0.0.1:4444
"""

import argparse
from base64 import b64decode
from pathlib import Path
import tempfile

from smoke_core_review import wait_for_control
from smoke_editor_demo import CONTROL, ELEMENT, END, ENTER, Firefox, downloaded_docx, file_action, wait_for, writer_group


TOOLBAR = "#workspace-tools"
FIND = "#workspace-find"
MARKS = f"{TOOLBAR} button[title^='Show paragraph']"
FIT = f"{TOOLBAR} button[aria-pressed]:not([title])"
ZOOM = f"{TOOLBAR} button[aria-label='Zoom in']"
RESET = f"{TOOLBAR} button[aria-label='Zoom in'] + button"
PRINT = f"{TOOLBAR} button[title^='Print visible']"
NEXT = f"{TOOLBAR} button[aria-label='Next match']"
PREVIOUS = f"{TOOLBAR} button[aria-label='Previous match']"
SHIFT, ESCAPE, TAB = "\ue008", "\ue00c", "\ue004"


def fixture(path, document):
    source = document()
    source.add_heading("North [pilot]", level=1)
    split = source.add_paragraph("North [pi")
    split.add_run("lot]").bold = True
    split.add_run(" is open.")
    for number in range(35):
        source.add_paragraph(f"Long document witness {number}.")
    source.add_heading("Closing North", level=2)
    source.save(path)


def status(browser, expected):
    wait_for(lambda: browser.evaluate(
        "return document.querySelector('#workspace-find-status').textContent.trim();"
    ) == expected, f"Find status: {expected!r}")


def print_surface(browser, *, preserving):
    browser.evaluate("window.print = () => { window.requestedPrint = true; };")
    browser.click(PRINT)
    assert browser.evaluate("return window.requestedPrint === true;")
    # Evaluate the actual print CSS against live editor content without an OS
    # dialog, then have WebDriver independently produce a print-mode PDF.
    visible = browser.evaluate("""
        const sheets = Array.from(document.styleSheets);
        const media = sheets.flatMap(sheet => Array.from(sheet.cssRules))
            .find(rule => rule.conditionText === 'print' &&
                  Array.from(rule.cssRules).some(item => item.selectorText === '#app')).media;
        media.mediaText = 'screen';
        try {
            return ['#page', '#core-rows', '.core-row-label', '.app-bar',
                    '#workspace-tools', '.workspace-view-overlay']
                .map(selector => !!document.querySelector(selector)?.getClientRects().length);
        } finally {
            media.mediaText = 'print';
        }
    """)
    assert visible == [not preserving, preserving, False, False, False, False], visible
    pdf = b64decode(browser.command("/print", "POST", {"background": True}))
    assert pdf.startswith(b"%PDF-") and len(pdf) > 1000


def run(browser, base, source, downloads):
    browser.command("/window/rect", "POST", {"width": 1350, "height": 880})
    browser.command("/url", "POST", {"url": f"{base}/"})
    browser.click("#text-view-tab")
    writer_group(browser, "#text-view-panel", "Navigation")
    wait_for_control(browser, FIND)
    picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
    browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
    wait_for(lambda: browser.evaluate(
        "return document.querySelector('#page').innerText.includes('Closing North');"
    ), "opened text copy")
    browser.click("#text-view-tab")
    writer_group(browser, "#text-view-panel", "Navigation")

    before = browser.evaluate("return document.querySelector('#page').innerHTML;")
    browser.click(FIND)
    browser.keys("[PILOT]")
    status(browser, "1 of 2 matches")
    browser.keys(ENTER, SHIFT)
    status(browser, "2 of 2 matches")
    browser.keys(ENTER)
    status(browser, "1 of 2 matches")
    browser.click(NEXT)
    status(browser, "2 of 2 matches")
    browser.click(PREVIOUS)
    status(browser, "1 of 2 matches")
    browser.keys(ESCAPE)
    status(browser, "")
    browser.keys("not in the document")
    status(browser, "No matches")
    browser.keys(ESCAPE)
    browser.keys("[pilot]")
    status(browser, "1 of 2 matches")
    assert not browser.evaluate("return !!document.querySelector('.workspace-outline');")

    # The observer must pick up live native editing/undo without selecting a
    # match (doing that would clobber the selection used by editing commands).
    browser.click("#page")
    browser.keys(END, CONTROL)
    browser.keys(" [pilot]")
    status(browser, "1 of 3 matches")
    browser.keys("z", CONTROL)
    status(browser, "1 of 2 matches")
    assert browser.evaluate("return document.querySelector('#page').innerHTML;") == before

    browser.evaluate("""
        const page = document.querySelector('#page');
        page.focus();
        getSelection().setBaseAndExtent(page.firstChild, 5, page.firstChild, 0);
    """)
    writer_group(browser, "#text-view-panel", "Display")
    browser.click(MARKS)
    browser.evaluate("""
        const page = document.querySelector('#page');
        window.scrollBy(0, page.getBoundingClientRect().top - 120);
    """)
    wait_for(lambda: browser.evaluate(
        "return document.querySelector('.workspace-view-overlay')?.textContent.includes('¶');"
    ), "visible nonprinting paragraph marks")
    height = "return document.querySelector('#page').getBoundingClientRect().height;"
    initial = browser.evaluate(height)
    browser.click(ZOOM)
    assert browser.evaluate(height) > initial
    assert browser.evaluate("return getSelection().toString();") == "North"
    assert browser.evaluate("return getSelection().anchorOffset > getSelection().focusOffset;")
    browser.click(RESET)
    assert browser.evaluate(height) == initial
    width = "return document.querySelector('.sheet').getBoundingClientRect().width;"
    initial_width = browser.evaluate(width)
    browser.click(FIT)
    assert browser.evaluate(width) > initial_width
    assert browser.evaluate("return document.querySelector('#page').innerHTML;") == before
    print_surface(browser, preserving=False)

    wait_for_control(browser, "#core-open")
    browser.click("#core-open")
    wait_for_control(browser, "#docx-view-tab")
    browser.click("#docx-view-tab")
    writer_group(browser, "#docx-view-panel", "Navigation")
    status(browser, "1 of 2 matches")
    selection = "return [getSelection().toString(), getSelection().anchorOffset, getSelection().focusOffset];"
    before_selection = browser.evaluate(selection)
    browser.click(NEXT)
    status(browser, "2 of 2 matches")
    match = browser.evaluate("""
        const [range] = CSS.highlights.get('workspace-current');
        return [range.toString(), range.startContainer !== range.endContainer,
                !!range.endContainer.parentElement.closest('strong')];
    """)
    assert match == ["[pilot]", True, True], f"Find did not span formatting runs: {match}"
    assert browser.evaluate(selection) == before_selection
    core_html = browser.evaluate("return document.querySelector('#core-rows').innerHTML;")
    browser.click(".workspace-outline summary")
    wait_for_control(browser, ".workspace-outline nav li:last-child button")
    browser.evaluate("document.querySelector('.workspace-outline summary').focus();")
    browser.keys(TAB + TAB)
    assert browser.evaluate("return document.activeElement.textContent.trim();") == "Closing North"
    browser.keys(ENTER)
    wait_for(lambda: browser.evaluate("""
        const heading = document.querySelector('#core-rows h2');
        const y = heading.getBoundingClientRect().top;
        return y > document.querySelector('#workspace-tools').getBoundingClientRect().bottom &&
               y < innerHeight;
    """), "last heading revealed by keyboard")
    assert browser.evaluate("return document.querySelector('#core-rows').innerHTML;") == core_html
    writer_group(browser, "#docx-view-panel", "Display")
    print_surface(browser, preserving=True)
    file_action(browser, "#download-original")
    download = wait_for(lambda: downloaded_docx(downloads), "unmodified DOCX download")
    assert download.read_bytes() == source.read_bytes()
    assert browser.evaluate("return document.querySelector('#fmt-undo').disabled")
    browser.click("#core-close")
    status(browser, "1 of 2 matches")
    assert browser.evaluate("return document.querySelector('#page').innerHTML;") == before

    browser.command("/window/rect", "POST", {"width": 430, "height": 620})
    writer_group(browser, "#text-view-panel", "Navigation")
    browser.click(FIND)
    browser.keys(ENTER)
    status(browser, "2 of 2 matches")
    toolbar_layout = browser.evaluate("""
        const toolbar = document.querySelector('#workspace-tools');
        const status = document.querySelector('.status-bar');
        return [getComputedStyle(toolbar).position, getComputedStyle(status).position,
                toolbar.scrollWidth, toolbar.clientWidth];
    """)
    assert toolbar_layout[:2] == ["static", "static"] and toolbar_layout[2] <= toolbar_layout[3], (
        f"Wrapped workspace controls overlay or overflow the narrow viewport: {toolbar_layout}"
    )


def main():
    from docx import Document

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base")
    parser.add_argument("--driver", default="http://127.0.0.1:4444")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="rocx-view-smoke-", dir=Path.home()) as root:
        source, downloads = Path(root) / "tools.docx", Path(root) / "downloads"
        downloads.mkdir()
        fixture(source, Document)
        browser = Firefox(args.driver, downloads)
        try:
            run(browser, args.base.rstrip("/"), source, downloads)
        finally:
            browser.command("", "DELETE")
    print("Firefox workspace tools: Find, outline, zoom, marks, print, and byte-identical DOCX")


if __name__ == "__main__":
    main()
