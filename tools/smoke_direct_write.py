#!/usr/bin/env python3
"""Smoke-test direct paragraph writing in headless Firefox.

Start the compiled native editor and geckodriver
on port 4444. Then run:
    .venv/bin/python tools/smoke_direct_write.py http://127.0.0.1:8000

Requires Firefox, geckodriver, and python-docx. No live provider is needed.
"""

import argparse
from pathlib import Path
import tempfile

from smoke_core_review import review_rows, wait_for_control
from smoke_editor_demo import CONTROL, ELEMENT, END, Firefox, wait_for, writer_group
from smoke_paragraph_editor import NS, assert_main_matches, download, main_parts


OLD = "🌱 The pilot starts."
SUFFIX = " Bring notes."
NEW = OLD + SUFFIX
REFILLED = "The pilot restarts."
BOLD = "Keep this bold."
CELL = "Keep this table cell."
HEADER = "Keep this header."
TABLE_ROW = "[Table — read-only]"
TARGET_ROW = '#core-rows [data-core-row][data-core-index="2"]'
BACKSPACE = "\ue003"


def write_fixture(path, document):
    fixture = document()
    fixture.add_paragraph().add_run(BOLD).bold = True
    fixture.add_table(rows=1, cols=1).cell(0, 0).text = CELL
    fixture.add_paragraph(OLD)
    fixture.sections[0].header.paragraphs[0].text = HEADER
    fixture.save(path)


def assert_preserved(source, output, document, text):
    edited = document(output)
    assert [p.text for p in edited.paragraphs] == [BOLD, text], "Wrong paragraph text in DOCX"
    assert edited.paragraphs[0].runs[0].bold is True, "Unrelated bold run was changed"
    assert edited.tables[0].cell(0, 0).text == CELL, "Unrelated table cell was changed"
    assert edited.sections[0].header.paragraphs[0].text == HEADER, "Header was changed"

    expected, actual = main_parts(source, output)
    target = expected.find("./w:body/w:p[2]/w:r/w:t", NS)
    assert target is not None and target.text == OLD, "Missing plain target run in fixture"
    target.text = text
    assert_main_matches(expected, actual)


def draft_text(browser):
    return browser.evaluate("""
        const draft = document.querySelector('#paragraph-draft');
        if (!draft?.getClientRects().length) return null;
        return draft.value ?? draft.textContent;
    """)


def begin_draft(browser, text, *, existing_selection=False):
    # ESR can update activeElement in a background window without dispatching
    # focus to the row. The focus-before-selectionchange witness requires a
    # foreground window, not merely a WebDriver browsing context.
    if not browser.evaluate("return document.hasFocus();"):
        browser.command("/window", "POST", {"handle": browser.command("/window")})
        wait_for(lambda: browser.evaluate("return document.hasFocus();"), "native editor window receives focus")
    try:
        focus = browser.evaluate(f"""
            const row = document.querySelector({TARGET_ROW!r});
            const wasDisabled = document.querySelector('#paragraph-edit').disabled;
            let rangeAtFocus = false;
            if ({str(existing_selection).lower()}) {{
                // Exercise focus before the asynchronous selection event.
                window.holdSelectionChange = event => event.stopImmediatePropagation();
                document.addEventListener('selectionchange', window.holdSelectionChange, true);
                row.addEventListener('focus', () => {{
                    const selection = document.getSelection();
                    rangeAtFocus = selection.anchorNode === row.firstChild && selection.anchorOffset === 2 &&
                        selection.focusNode === row.firstChild && selection.focusOffset === 7;
                }}, {{once: true}});
                document.getSelection().setBaseAndExtent(row.firstChild, 2, row.firstChild, 7);
            }}
            row?.focus();
            return {{windowFocused: document.hasFocus(), rowFocused: document.activeElement === row,
                wasDisabled, rangeAtFocus}};
        """)
        assert focus["windowFocused"] and focus["rowFocused"], f"Could not focus the eligible paragraph: {focus}"
        if existing_selection:
            assert focus["wasDisabled"] and focus["rangeAtFocus"], (
                f"Expected a disabled command and a row focus event with the existing range: {focus}"
            )
        wait_for(lambda: browser.evaluate("return !document.querySelector('#paragraph-edit').disabled;"),
                 "row focus enables Edit paragraph before any blocked selectionchange is released")
    finally:
        if existing_selection:
            browser.evaluate("""
                document.removeEventListener('selectionchange', window.holdSelectionChange, true);
                delete window.holdSelectionChange;
            """)
    writer_group(browser, "#docx-home-panel", "Paragraph")
    wait_for_control(browser, "#paragraph-edit")
    browser.click("#paragraph-edit")
    wait_for(
        lambda: draft_text(browser) == text and browser.evaluate(
            'return document.activeElement?.id === "paragraph-draft";'
        ),
        f"focused draft starts with {text!r}",
    )
    if existing_selection:
        assert browser.evaluate("""
            const draft = document.querySelector('#paragraph-draft');
            return [draft.selectionStart, draft.selectionEnd];
        """) == [2, 7], "Draft lost the native selection after the astral character"
    browser.keys(END, CONTROL)


def apply_draft(browser, text):
    wait_for_control(browser, "#paragraph-apply")
    browser.click("#paragraph-apply")
    wait_for(lambda: review_rows(browser) == [BOLD, TABLE_ROW, text], f"apply sets target row to {text!r}")
    wait_for(lambda: draft_text(browser) is None, "apply closes the draft")


def undo_document(browser, text):
    wait_for_control(browser, "#fmt-undo")
    browser.click("#fmt-undo")
    wait_for(lambda: review_rows(browser) == [BOLD, TABLE_ROW, text], f"document undo restores {text!r}")


def open_fixture(browser, base, source):
    browser.command("/url", "POST", {"url": f"{base}/"})
    wait_for(
        lambda: browser.evaluate('return document.querySelector("#page")?.isContentEditable;'),
        "sample loaded",
    )
    picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
    browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
    wait_for_control(browser, "#core-open")
    browser.click("#core-open")
    wait_for(lambda: review_rows(browser) == [BOLD, TABLE_ROW, OLD], "uploaded preserving rows")
    assert browser.evaluate('return document.querySelector("#fmt-undo")?.disabled;'), (
        "Fresh opening has document undo history"
    )


def check_first_edit_undo(browser, source, downloads, document, original):
    begin_draft(browser, OLD)
    browser.keys("x")
    wait_for(lambda: draft_text(browser) == OLD + "x", "trusted key changes the draft")
    browser.keys("z", CONTROL)
    wait_for(lambda: draft_text(browser) == OLD, "Ctrl+Z undoes typing inside the draft")
    browser.keys(" Cancel this.")
    wait_for(lambda: draft_text(browser) == OLD + " Cancel this.", "draft contains canceled text")
    wait_for_control(browser, "#paragraph-cancel")
    browser.click("#paragraph-cancel")
    wait_for(lambda: draft_text(browser) is None, "cancel closes the draft")
    assert review_rows(browser) == [BOLD, TABLE_ROW, OLD], "Cancel changed the source paragraph"
    assert browser.evaluate('return document.querySelector("#fmt-undo")?.disabled;'), (
        "Cancel created a document undo entry"
    )

    begin_draft(browser, OLD)
    browser.keys(SUFFIX)
    wait_for(lambda: draft_text(browser) == NEW, "trusted keys append text to the draft")
    apply_draft(browser, NEW)
    edited = download(browser, downloads)
    assert_preserved(source, edited, document, NEW)
    edited.unlink()
    undo_document(browser, OLD)
    undone = download(browser, downloads)
    assert undone.read_bytes() == original, "First document undo did not restore exact upload bytes"
    undone.unlink()


def check_blank_row_refill(browser, source, downloads, document):
    begin_draft(browser, OLD, existing_selection=True)
    browser.keys("a", CONTROL)
    browser.keys(BACKSPACE)
    wait_for(lambda: draft_text(browser) == "", "Ctrl+A and Backspace empty the draft")
    apply_draft(browser, "")
    blank = download(browser, downloads)
    assert_preserved(source, blank, document, "")
    blank_bytes = blank.read_bytes()
    blank.unlink()

    begin_draft(browser, "")
    browser.keys(REFILLED)
    wait_for(lambda: draft_text(browser) == REFILLED, "trusted keys refill the committed blank row")
    apply_draft(browser, REFILLED)
    refilled = download(browser, downloads)
    assert_preserved(source, refilled, document, REFILLED)
    refilled.unlink()

    undo_document(browser, "")
    undone = download(browser, downloads)
    assert undone.read_bytes() == blank_bytes, "Document undo did not restore exact blank DOCX bytes"
    undone.unlink()


def smoke(browser, base, source, downloads, document):
    write_fixture(source, document)
    original = source.read_bytes()

    open_fixture(browser, base, source)
    check_first_edit_undo(browser, source, downloads, document, original)
    print("PASS: draft typing, draft undo, cancel, and first document undo matches the upload byte for byte")

    # Reupload into a fresh opening so this journey does not depend on the
    # first edit or consume any of its bounded document undo history.
    open_fixture(browser, base, source)
    check_blank_row_refill(browser, source, downloads, document)
    assert source.read_bytes() == original, "Original upload changed on disk"
    print("PASS: deleted and refilled a committed blank row; preserved DOCX readback and byte-exact blank undo")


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
    with tempfile.TemporaryDirectory(prefix="rocx-direct-write-", dir=Path.home()) as scratch:
        root = Path(scratch)
        downloads = root / "downloads"
        downloads.mkdir()
        browser = Firefox(args.driver, downloads)
        try:
            smoke(browser, args.base_url.rstrip("/"), root / "Direct writing fixture.docx", downloads, Document)
        finally:
            browser.command("", "DELETE")


if __name__ == "__main__":
    main()
