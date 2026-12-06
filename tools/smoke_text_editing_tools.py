#!/usr/bin/env python3
"""Check text-copy editing tools in Firefox against a running editor demo."""

import argparse
import os
from urllib.error import HTTPError

from smoke_editor_demo import (
    CONTROL, END, ENTER, Firefox, file_action, request_json, wait_for, wait_for_file_action, writer_group,
)


class ClipboardFirefox(Firefox):
    """Allow the real clipboard read without an OS permission UI in headless Firefox."""

    def __init__(self, driver):
        self.driver = driver.rstrip("/")
        options = {"args": ["-headless"], "prefs": {"dom.events.testing.asyncClipboard": True}}
        if binary := os.environ.get("FIREFOX_BIN"):
            options["binary"] = binary
        self.session = request_json(
            f"{self.driver}/session",
            "POST",
            {"capabilities": {"alwaysMatch": {
                "browserName": "firefox", "moz:firefoxOptions": options,
                "unhandledPromptBehavior": "ignore",
            }}},
        )["value"]["sessionId"]


def smoke(browser, base):
    browser.command("/url", "POST", {"url": f"{base}/"})

    def text():
        return browser.evaluate('return document.querySelector("#page")?.innerText')

    def status():
        return browser.evaluate('return document.querySelector("#text-tools-status")?.textContent')

    def selection():
        return browser.evaluate("return getSelection().toString()")

    def set_field(selector, value):
        browser.click(selector)
        browser.keys("a", CONTROL)
        browser.keys(value or "\ue003")  # Backspace clears an empty replacement field.

    def page_end():
        browser.click("#page")
        browser.keys(END, CONTROL)

    def paste():
        writer_group(browser, "#text-home-panel", "Editing")
        browser.click("#text-paste-plain")

    def find_tools():
        writer_group(browser, "#text-home-panel", "Editing")
        if not browser.evaluate('return document.querySelector("#text-editing-tools details").open'):
            browser.click("#text-editing-tools details > summary")

    def handle_discard(accept):
        file_action(browser, "#text-new")

        def prompt():
            try:
                return browser.command("/alert/text")
            except HTTPError as error:
                if error.code != 404:
                    raise
                return None

        assert "discard" in wait_for(prompt, "unsaved changes prompt").lower()
        browser.command("/alert/accept" if accept else "/alert/dismiss", "POST", {})

    wait_for_file_action(browser, "#text-new")
    wait_for(lambda: browser.evaluate('return document.querySelector("#page")?.isContentEditable'),
              "editable sample and editing tools")
    browser.click("#page")
    browser.keys("a", CONTROL)
    browser.keys("x alpha ALPHA alpha")
    browser.keys(ENTER)
    browser.keys(ENTER)
    browser.keys("alpha")
    baseline = "x alpha ALPHA alpha\n\nalpha"
    assert text() == baseline
    find_tools()

    set_field("#text-find-query", "alpha")
    set_field("#text-replacement", "beta")
    browser.click("#text-find-next")
    assert selection() == "alpha"
    find_tools()
    browser.click("#text-replace")
    assert text() == "x beta ALPHA alpha\n\nalpha"
    browser.keys("z", CONTROL)
    assert text() == baseline, "Native Undo did not restore the replacement"

    find_tools()
    browser.click("#text-find-next")
    assert selection() == "alpha"
    browser.keys("\ue014")  # Right collapses this match to an editor caret.
    find_tools()
    browser.click("#text-replace")
    assert text() == baseline and "Find next" in status(), "A stale match was replaced"

    # Literal matching must not bridge an actual paragraph break.
    set_field("#text-find-query", "alphaalpha")
    browser.click("#text-replace-all")
    assert text() == baseline and status() == "No matches."

    # A prior native edit must remain on the undo stack. The blank line and
    # literal replacement cover multiline edits without reinterpreting `$`
    # or HTML, or touching different-case matches or surrounding text.
    set_field("#text-find-query", "ALPHA")
    set_field("#text-replacement", "ALPHA!")
    browser.click("#text-find-next")
    find_tools()
    browser.click("#text-replace")
    before_replace_all = "x alpha ALPHA! alpha\n\nalpha"
    assert text() == before_replace_all
    find_tools()
    set_field("#text-find-query", "alpha")
    literal = "$&<beta>$1"
    set_field("#text-replacement", literal)
    browser.click("#text-replace-all")
    after_replace_all = f"x {literal} ALPHA! {literal}\n\n{literal}"
    assert text() == after_replace_all and "Replaced 3 matches" in status(), (text(), status())
    browser.keys("z", CONTROL)
    assert text() == before_replace_all, "One Undo must revert the entire Replace All"
    browser.keys("z", CONTROL)
    assert text() == baseline, ("Replace All lost the older edit", text())
    browser.keys("y", CONTROL)
    assert text() == before_replace_all, "Redo did not replay the older edit"
    browser.keys("y", CONTROL)
    assert text() == after_replace_all, "One Redo must replay the entire Replace All"
    browser.keys("z", CONTROL)
    assert text() == before_replace_all
    browser.keys("z", CONTROL)
    assert text() == baseline

    find_tools()
    set_field("#text-replacement", "")
    browser.click("#text-find-next")
    find_tools()
    browser.click("#text-replace")
    assert text().count("alpha") == 2, "Empty replacement did not delete the match"
    browser.keys("z", CONTROL)
    assert text() == baseline

    writer_group(browser, "#text-home-panel", "Editing")
    browser.click("#text-spellcheck")
    assert browser.evaluate('return document.querySelector("#page").spellcheck') is False
    browser.click("#text-spellcheck")
    assert browser.evaluate('return document.querySelector("#page").spellcheck') is True

    # Copy real rich content with Ctrl+C, then use the text-copy paste button.
    browser.evaluate("""
        const source = document.createElement('div');
        source.id = 'smoke-clipboard-source';
        source.tabIndex = 0;
        source.innerHTML = '<b> clipboard</b>';
        document.body.prepend(source);
        source.focus();
        const range = document.createRange();
        range.selectNodeContents(source);
        getSelection().removeAllRanges();
        getSelection().addRange(range);
        document.addEventListener('copy', event => { window.smokeTrustedCopy = event.isTrusted; }, {once: true});
    """)
    browser.keys("c", CONTROL)
    assert browser.evaluate("return window.smokeTrustedCopy")
    browser.evaluate('document.querySelector("#smoke-clipboard-source").remove();')
    page_end()
    paste()
    wait_for(lambda: status() == "Pasted as plain text.", "paste via the real clipboard")
    assert text() == f"{baseline} clipboard"
    assert browser.evaluate('return !document.querySelector("#page").querySelector("b,strong")')
    browser.keys("z", CONTROL)
    assert text() == baseline
    page_end()
    browser.keys("v", CONTROL)
    assert text() == f"{baseline} clipboard", "Native paste shortcut was intercepted"
    browser.keys("z", CONTROL)
    assert text() == baseline

    # Stub only the browser's async clipboard boundary for deterministic failure and race tests.
    browser.evaluate("navigator.clipboard.readText = undefined;")
    paste()
    wait_for(lambda: "Clipboard reading is unavailable" in status(), "unavailable clipboard API")
    assert text() == baseline
    browser.evaluate("navigator.clipboard.readText = () => Promise.reject(new DOMException('Denied', 'NotAllowedError'));")
    page_end()
    paste()
    wait_for(lambda: "Could not read clipboard text" in status(), "clipboard permission failure")
    assert text() == baseline
    browser.evaluate("navigator.clipboard.readText = () => new Promise(resolve => { window.finishPaste = resolve; });")
    paste()
    wait_for(lambda: status() == "Reading clipboard…", "clipboard read in flight")
    page_end()
    browser.keys("!")
    browser.evaluate("window.finishPaste('must not be inserted'); delete navigator.clipboard.readText;")
    wait_for(lambda: "Paste canceled" in status(), "clipboard result rejected after an edit")
    assert text() == f"{baseline}!"

    set_field("#title", "Discarded title")
    handle_discard(False)
    assert text() == f"{baseline}!", "Canceling New document discarded edits"
    handle_discard(True)
    wait_for(lambda: text() == "", "blank new text copy after confirmation")
    assert browser.evaluate('return document.querySelector("#title").value') == "Untitled document"
    assert browser.evaluate('return !document.querySelector("#download-original")')
    browser.keys("z", CONTROL)
    assert text() == "", "Undo reached edits from the discarded document"
    browser.keys("New draft")
    assert text() == "New draft", "New document did not focus the editable page"
    browser.keys("z", CONTROL)
    assert text() == "", "Native Undo did not restore the new document baseline"
    browser.keys("y", CONTROL)
    assert text() == "New draft", "Native Redo did not restore the new draft"
    browser.click("#title")
    browser.keys("z", CONTROL)
    assert browser.evaluate('return document.querySelector("#title").value') == "Untitled document", \
        "Undo reached the title of the discarded document"

    # Firefox stores newlines in text nodes and a terminal caret pad in a
    # separate BR. Check actual text, including the two terminal newlines,
    # after deleting every match without deleting any paragraph boundaries.
    browser.click("#page")
    browser.keys("a", CONTROL)
    browser.keys("alpha")
    browser.keys(ENTER)
    browser.keys("alpha")
    browser.keys(ENTER)
    browser.keys(ENTER)

    def page_text_nodes():
        return browser.evaluate('return document.querySelector("#page").textContent')

    assert page_text_nodes() == "alpha\nalpha\n\n"
    find_tools()
    set_field("#text-find-query", "alpha")
    set_field("#text-replacement", "")
    browser.click("#text-replace-all")
    assert page_text_nodes() == "\n\n\n", "Deleting matches changed the paragraph breaks"
    browser.keys("z", CONTROL)
    assert page_text_nodes() == "alpha\nalpha\n\n"
    browser.keys("y", CONTROL)
    assert page_text_nodes() == "\n\n\n"
    print("PASS: Firefox find/replace, atomic Replace All with Undo/Redo, clipboard and failures, spellcheck, and New document")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base_url", help="running editor demo URL")
    parser.add_argument("--driver", default="http://127.0.0.1:4444", help="geckodriver URL")
    args = parser.parse_args()
    browser = ClipboardFirefox(args.driver)
    try:
        smoke(browser, args.base_url.rstrip("/"))
    finally:
        browser.command("", "DELETE")


if __name__ == "__main__":
    main()
