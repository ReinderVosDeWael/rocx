#!/usr/bin/env python3
"""Smoke-test rewrite review in headless Firefox against the offline example provider.

Start the editor demo in offline example mode and geckodriver on port 4444,
then run .venv/bin/python tools/smoke_rewrite_demo.py http://127.0.0.1:8000.
Requires Firefox, geckodriver, and python-docx. See smoke_editor_demo.py for
download directory and Firefox executable requirements.
"""

import argparse
import json
import tempfile
from pathlib import Path

from smoke_editor_demo import CONTROL, Firefox, downloaded_docx, file_action, request_json, wait_for, writer_group


ESCAPE = "\ue00c"


def control_available(browser, selector):
    return browser.evaluate(f"""
        const control = document.querySelector({json.dumps(selector)});
        return !!control?.getClientRects().length && !control.disabled &&
            control.getAttribute("aria-disabled") !== "true";
    """)


def select_passage(browser, passage):
    # Place the real DOM selection precisely, independent of wrapping and window
    # size. Capture and all edits still go through the normal UI.
    selected = browser.evaluate(f"""
        const page = document.querySelector("#page");
        const passage = {json.dumps(passage)};
        page.focus();
        const walker = document.createTreeWalker(page, NodeFilter.SHOW_TEXT);
        for (let node; (node = walker.nextNode());) {{
            const offset = node.data.indexOf(passage);
            if (offset < 0) continue;
            const range = document.createRange();
            range.setStart(node, offset);
            range.setEnd(node, offset + passage.length);
            const selection = window.getSelection();
            selection.removeAllRanges();
            selection.addRange(range);
            return selection.toString();
        }}
        return null;
    """)
    assert selected == passage, f"Could not select sample passage: {passage!r}"


def preview(browser):
    return browser.evaluate("""
        const before = document.querySelector("#rewrite-before");
        const after = document.querySelector("#rewrite-after");
        if (!before || !after) return null;
        return [before.value ?? before.textContent, after.value ?? after.textContent];
    """)


def smoke(browser, base, downloads, open_docx):
    sample = request_json(f"{base}/api/sample")
    title, paragraphs = sample["title"], sample["paragraphs"]
    original = "\n".join(paragraphs)
    passage = "At the end of the pilot, staff will count packets taken"
    assert original.count(passage) == 1, "Expected a unique rewrite passage in the sample"
    prefix, suffix = original.split(passage)
    assert prefix and suffix, "Expected text on both sides of the rewrite passage"

    browser.command("/url", "POST", {"url": f"{base}/"})

    def expect_document(expected, label, *, expected_title=title):
        wait_for(lambda: browser.evaluate("""
            const page = document.querySelector("#page");
            return page?.isContentEditable
                ? [document.querySelector("#title").value, page.innerText]
                : null;
        """) == [expected_title, expected], label)

    def propose(selection, expected):
        # Select in the document first; moving focus back to the page after
        # opening Rewrite correctly dismisses the flyout.
        select_passage(browser, selection)
        browser.click("#text-review-tab")
        writer_group(browser, "#text-review-panel", "Rewrite")
        wait_for(lambda: control_available(browser, "#rewrite-start"), "capture control enabled")
        browser.click("#rewrite-start")
        browser.click("#rewrite-instruction")
        browser.keys("a", CONTROL)
        browser.keys("Make this passage more concise.")
        wait_for(lambda: control_available(browser, "#rewrite-generate"), "generate control enabled")
        browser.click("#rewrite-generate")
        wait_for(lambda: control_available(browser, "#rewrite-accept"), "proposal ready for review")
        before, after = wait_for(lambda: preview(browser), "before and after preview available")
        assert before == selection, f"Preview before: {before!r}; expected {selection!r}"
        assert after.strip() and after != before, f"Expected a distinct replacement, got {after!r}"
        expect_document(expected, "generation leaves document unchanged")
        return after

    expect_document(original, "sample loaded")
    first_proposal = propose(passage, original)
    browser.keys(ESCAPE)
    wait_for(lambda: not control_available(browser, "#rewrite-accept"), "Escape closes Rewrite")
    writer_group(browser, "#text-review-panel", "Rewrite")
    assert preview(browser) == [passage, first_proposal], "Closing Rewrite lost the pending proposal"
    browser.click("#rewrite-reject")
    wait_for(lambda: preview(browser) is None, "reject discards proposal, not just the flyout")
    expect_document(original, "reject leaves original document")

    replacement = propose(passage, original)
    accepted = prefix + replacement + suffix
    browser.click("#rewrite-accept")
    expect_document(accepted, "accept replaces exactly the selected passage")
    browser.click("#page")
    browser.keys("z", CONTROL)
    expect_document(original, "one Ctrl+Z restores the original document")
    browser.keys("y", CONTROL)
    expect_document(accepted, "Ctrl+Y restores the accepted replacement")

    file_action(browser, "#download")
    path = wait_for(lambda: downloaded_docx(downloads), "completed browser DOCX download")
    actual = [paragraph.text for paragraph in open_docx(path).paragraphs]
    expected = [title, *accepted.split("\n")]
    assert actual == expected, f"Downloaded DOCX paragraphs: {actual!r}; expected {expected!r}"

    # Edit outside the proposal range. A stale proposal must become
    # unacceptably out of date even when its original passage is still intact.
    later_passage = "We propose a free seed library at Maple Branch, starting with a six-week spring pilot."
    propose(later_passage, accepted)
    # Firefox ESR can leave Ctrl+End at the start after focusing this editor.
    # Set only the caret, as with select_passage; type through WebDriver below.
    focused = browser.evaluate("""
        const page = document.querySelector("#page");
        page.focus();
        const range = document.createRange();
        range.selectNodeContents(page);
        range.collapse(false);
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        return document.activeElement === page && selection.isCollapsed;
    """)
    assert focused, "Could not focus the editor with a collapsed selection"
    # Moving the caret may already dismiss the review. In either case the
    # next human edit must survive, with no old proposal left to accept.
    typed = " Keep this human edit."
    browser.keys(typed)
    expect_document(accepted + typed, "typed edit leaves the proposed passage unchanged")
    wait_for(lambda: preview(browser) is None, "edit invalidates proposal, not just the flyout")
    expect_document(accepted + typed, "stale proposal does not overwrite the human edit")

    # Editing the title doesn't move the body caret, so this time native
    # document input must dismiss an active review.
    propose(later_passage, accepted + typed)
    browser.click("#title")
    browser.keys("a", CONTROL)
    # Clicking outside closes the ribbon flyout, but must not discard its
    # pending proposal until actual document input changes the revision.
    assert browser.evaluate("return !!document.querySelector('#rewrite-accept');"), \
        "Title focus dismissed the proposal before typing"
    revised_title = title + " (revised)"
    browser.keys(revised_title)
    wait_for(lambda: browser.evaluate("return !document.querySelector('#rewrite-accept');"),
             "title input invalidates active proposal")
    assert browser.evaluate("""
        return document.querySelector(".rewrite-status").textContent.startsWith("Document changed.");
    """), "Expected invalidation by document input, not by caret movement"
    expect_document(accepted + typed, "stale proposal leaves both edits intact", expected_title=revised_title)

    print(
        f"PASS: reviewed, rejected, accepted, undid/redid, reopened {path.name}, "
        "invalidated stale proposal"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base_url", help="running editor demo URL (offline example provider)")
    parser.add_argument("--driver", default="http://127.0.0.1:4444", help="geckodriver URL")
    args = parser.parse_args()
    try:
        from docx import Document
    except ImportError:
        parser.error("python-docx is required; use the repository's Python environment")

    # Snap Firefox cannot see the host's /tmp; reuse the editor smoke's location.
    with tempfile.TemporaryDirectory(prefix="rocx-rewrite-download-", dir=Path.home()) as scratch:
        downloads = Path(scratch)
        browser = Firefox(args.driver, downloads)
        try:
            smoke(browser, args.base_url.rstrip("/"), downloads, Document)
        finally:
            browser.command("", "DELETE")


if __name__ == "__main__":
    main()
