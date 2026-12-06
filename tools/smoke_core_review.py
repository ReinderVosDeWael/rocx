#!/usr/bin/env python3
"""Smoke-test source-preserving DOCX review in headless Firefox.

Start the compiled editor demo in offline example mode with the native rocx
Python binding available, and geckodriver on port 4444. Then run:
    .venv/bin/python tools/smoke_core_review.py http://127.0.0.1:8000

Requires Firefox, geckodriver, and python-docx. No live provider is needed.
"""

import argparse
from hashlib import sha256
import tempfile
from pathlib import Path
from zipfile import ZipFile

from smoke_editor_demo import CONTROL, ELEMENT, Firefox, downloaded_docx, file_action, request_json, wait_for, writer_group


TITLE = "Source-preserving review"
DUPLICATE = "🌱 old"
UPDATED = "🌱 new"
CONCISE_TARGET = "We met in order to plan the pilot."
CONCISE_UPDATED = "We met to plan the pilot."
BOLD = "Keep the bold run"
HEADER = "Keep the header"
MAIN = "word/document.xml"


def write_fixture(path, document):
    fixture = document()
    fixture.add_paragraph(TITLE, style="Title")
    cell = fixture.add_table(rows=1, cols=1).cell(0, 0)
    cell.text = DUPLICATE
    cell.add_paragraph("Another cell paragraph")
    fixture.add_paragraph(DUPLICATE)
    target = fixture.add_paragraph("🌱 ")
    target.add_run("old")
    concise = fixture.add_paragraph("We met ")
    concise.add_run("in order to")
    concise.add_run(" plan the pilot.")
    fixture.add_paragraph().add_run(BOLD).bold = True
    fixture.sections[0].header.paragraphs[0].text = HEADER
    fixture.save(path)


def assert_preserved(source, output, document, *, generated):
    from lxml import etree  # Installed with python-docx.

    edited = document(output)
    concise = CONCISE_UPDATED if generated else CONCISE_TARGET
    assert [p.text for p in edited.paragraphs] == [TITLE, DUPLICATE, UPDATED, concise, BOLD]
    assert edited.paragraphs[0].style.name == "Title"
    assert edited.paragraphs[-1].runs[0].bold is True
    assert [p.text for p in edited.tables[0].cell(0, 0).paragraphs] == [
        DUPLICATE, "Another cell paragraph",
    ]
    assert edited.sections[0].header.paragraphs[0].text == HEADER

    with ZipFile(source) as before, ZipFile(output) as after:
        assert sorted(before.namelist()) == sorted(after.namelist()), "DOCX package members changed"
        for name in before.namelist():
            if name != MAIN:
                assert before.read(name) == after.read(name), f"Unexpected change to {name}"
        expected = etree.fromstring(before.read(MAIN))
        actual = etree.fromstring(after.read(MAIN))

    # The third direct paragraph is the target. The title is first and the
    # intervening table occupies a body slot, not a direct paragraph index.
    ns = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
    changes = [(3, "old", "new")]
    if generated:
        changes.append((4, "in order to", "to"))
    for index, old, new in changes:
        selected = expected.find(f"./w:body/w:p[{index}]/w:r[2]/w:t", ns)
        assert selected is not None and selected.text == old
        selected.text = new
    assert etree.tostring(actual, method="c14n", exclusive=True) == etree.tostring(
        expected, method="c14n", exclusive=True,
    ), "Main-part markup differed outside the selected text"


def wait_for_control(browser, selector):
    wait_for(lambda: browser.evaluate(f"""
        const control = document.querySelector({selector!r});
        return !!control?.getClientRects().length && !control.disabled;
    """), f"{selector} visible and enabled")


def review_rows(browser):
    return browser.evaluate("""
        return Array.from(document.querySelectorAll("#core-rows [data-core-row]"),
            row => row.textContent);
    """)


def select_target(browser, row_text, passage):
    # Use the last matching direct row, not text lookup alone. Setting a DOM
    # Range keeps the selection deterministic without exercising internal state.
    return browser.command("/execute/sync", "POST", {"args": [row_text, passage], "script": """
        const [rowText, passage] = arguments;
        const rows = Array.from(document.querySelectorAll('#core-rows [data-candidate="true"]'));
        const row = rows.filter(row => row.textContent === rowText).at(-1);
        const node = row?.firstChild;
        if (!node || node.nodeType !== Node.TEXT_NODE || node.data !== rowText) return null;
        const start = node.data.indexOf(passage); // UTF-16 offset; the first target starts after an astral scalar.
        if (start === -1) return null;
        const range = new Range();
        range.setStart(node, start);
        range.setEnd(node, start + passage.length);
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        return range.toString();
    """})


def review_and_download(browser, downloads, row, old, new, *, instruction=None):
    before_rows = review_rows(browser)
    browser.click("#docx-review-tab")
    assert select_target(browser, row, old) == old, f"Could not select {old!r} in {row!r}"
    writer_group(browser, "#docx-review-panel", "Replacement")
    wait_for_control(browser, "#core-stage")
    browser.click("#core-stage")
    if instruction is None:
        field, action, text = "#core-replacement", "#core-preview", new
    else:
        field, action, text = "#core-instruction", "#core-generate", instruction
    wait_for_control(browser, field)
    browser.click(field)
    browser.keys("a", CONTROL)
    browser.keys(text)
    wait_for_control(browser, action)
    browser.click(action)

    wait_for_control(browser, "#core-accept")
    before, after, digest = browser.evaluate("""
        return ["#core-before", "#core-after", "#core-output-sha256"]
            .map(selector => document.querySelector(selector)?.textContent);
    """)
    assert (before, after) == (old, new), f"Unexpected review: {before!r} → {after!r}"
    assert review_rows(browser) == before_rows, "Preview changed the open document"

    browser.click("#core-accept")
    target = max(index for index, text in enumerate(before_rows) if text == row)
    expected_rows = before_rows.copy()
    expected_rows[target] = row.replace(old, new, 1)
    wait_for(lambda: review_rows(browser) == expected_rows, "accepted edit changes only the target row")
    file_action(browser, "#core-download")
    output = wait_for(lambda: downloaded_docx(downloads), "completed edited DOCX download")
    assert sha256(output.read_bytes()).hexdigest() == digest, "Download differs from reviewed preview bytes"
    return output


def check_session_history(browser, downloads, current_digest, earlier_digest, original_digest):
    file_action(browser, "#file-session-history")
    panel = "#native-file-dialog[open] details.rewrite-panel"
    summary = f"{panel} > summary"
    assert browser.evaluate(f"return document.querySelector({summary!r})?.textContent;") == "Session history"
    browser.click(summary)
    rows = f"{panel}[open] > ul > li"
    entries = wait_for(lambda: browser.evaluate(f"""
        return Array.from(document.querySelectorAll({rows!r}),
            entry => [entry.querySelector("strong")?.textContent ?? "",
                      entry.querySelector(".core-digest code")?.textContent]);
    """), "session history entries")
    assert len(entries) == 3, f"Unexpected session history: {entries!r}"
    current, earlier, original = entries
    assert current == ["Current revision", current_digest], current
    assert earlier[0].startswith("Earlier revision ") and earlier[1] == earlier_digest, earlier
    assert original == ["Original upload", original_digest], original

    download = f'{panel} [role="group"][aria-label^="Earlier revision "] > button:first-of-type'
    wait_for_control(browser, download)
    assert browser.evaluate(f"return document.querySelector({download!r}).textContent.trim();") == "Download DOCX"
    browser.click(download)
    output = wait_for(lambda: downloaded_docx(downloads), "earlier DOCX downloaded from session history")
    earlier_bytes = output.read_bytes()
    output.unlink()
    assert sha256(earlier_bytes).hexdigest() == earlier_digest, "History download differs from manual revision"

    restore = f'{panel} [role="group"][aria-label^="Earlier revision "] > button:last-of-type'
    before = review_rows(browser)
    browser.command("/window", "POST", {"handle": browser.command("/window")})
    # Request a nonexistent revision once, using the actual restore endpoint.
    # Hold its response long enough to verify Escape cannot abandon a request
    # that might already have changed the working head.
    browser.evaluate("""
        const fetchLive = window.fetch;
        window.fetch = (url, options) => {
            if (url !== '/api/core/restore') return fetchLive(url, options);
            window.fetch = fetchLive;
            const payload = JSON.parse(options.body);
            payload.target = (payload.target[0] === '0' ? '1' : '0') + payload.target.slice(1);
            const rejected = fetchLive(url, {...options, body: JSON.stringify(payload)});
            return new Promise((resolve, reject) => {
                window.releaseRestoreFailure = () => rejected.then(resolve, reject);
            });
        };
    """)
    browser.click(restore)
    wait_for(lambda: browser.evaluate("""
        return document.querySelector('#close-native-file')?.disabled &&
            document.querySelector('#history-restore-status')?.textContent.includes('Restoring');
    """), "pending working revision restore")
    browser.keys("\ue00c")  # Escape
    assert browser.evaluate("return document.querySelector('#native-file-dialog').open;")
    browser.evaluate("releaseRestoreFailure();")
    wait_for(lambda: browser.evaluate("""
        const dialog = document.querySelector('#native-file-dialog');
        return dialog.open && dialog.contains(document.activeElement) &&
            dialog.querySelector('[role=status]#history-restore-status').textContent.includes('revision is unavailable');
    """), "restore failure announced inside the open history dialog")
    assert review_rows(browser) == before, "Failed restore changed the open document"

    browser.keys("\ue00c")
    wait_for(lambda: browser.evaluate("""
        return !document.querySelector('#native-file-dialog').open &&
            document.activeElement.id === 'writer-file';
    """), "canceling session history returns focus to File")
    assert review_rows(browser) == before

    focus_source_row(browser, UPDATED, "new")
    file_action(browser, "#file-session-history")
    browser.click(summary)
    wait_for_control(browser, restore)
    browser.evaluate("""
        window.fileFocusedDuringRestore = false;
        document.querySelector('#writer-file').addEventListener('focus', () => {
            window.fileFocusedDuringRestore = true;
        }, {once: true});
    """)
    browser.click(restore)
    wait_for(lambda: browser.evaluate("""
        return !document.querySelector('#native-file-dialog').open &&
            document.activeElement.matches('#core-rows [data-core-row]') &&
            document.activeElement.textContent === '🌱 new' &&
            getSelection().toString() === 'new' &&
            document.querySelector('#docx-review-tab').getAttribute('aria-selected') === 'true' &&
            !window.fileFocusedDuringRestore;
    """), "working restore closes history and returns to the document without focusing File")
    assert CONCISE_TARGET in review_rows(browser), "Earlier working revision not restored"
    file_action(browser, "#core-download")
    restored = wait_for(lambda: downloaded_docx(downloads), "restored working DOCX download")
    assert restored.read_bytes() == earlier_bytes, "Restored working DOCX differs from earlier revision bytes"
    restored.unlink()

    # The generated revision replaces the active paragraph's selected text.
    # The row remains the best focus target, but must not reuse old offsets.
    focus_source_row(browser, CONCISE_TARGET, "in order to")
    restore_working_digest(browser, current_digest)
    assert_fresh_caret(browser, CONCISE_UPDATED)
    file_action(browser, "#core-download")
    restored = wait_for(lambda: downloaded_docx(downloads), "restored generated DOCX download")
    assert sha256(restored.read_bytes()).hexdigest() == current_digest
    restored.unlink()
    print("PASS: File history failure and cancel retain the document; successful restore returns to the editor and exports exact bytes")


def focus_source_row(browser, text, selection):
    browser.command("/window", "POST", {"handle": browser.command("/window")})
    assert browser.command("/execute/sync", "POST", {"args": [text], "script": """
        const row = [...document.querySelectorAll('#core-rows [data-core-row]')]
            .find(row => row.textContent === arguments[0]);
        row?.focus();
        return row === document.activeElement;
    """})
    assert select_target(browser, text, selection) == selection


def restore_working_digest(browser, digest):
    panel = "#native-file-dialog[open] details.rewrite-panel"
    file_action(browser, "#file-session-history")
    browser.click(f"{panel} > summary")
    group = wait_for(lambda: browser.command("/execute/sync", "POST", {"args": [digest], "script": """
        const entries = [...document.querySelectorAll('#native-file-dialog[open] details[open] li')];
        const entry = entries.find(item => item.querySelector('.core-digest code')?.textContent === arguments[0]);
        return entry?.querySelector('[role=group]')?.getAttribute('aria-label');
    """}), "working revision listed by exact digest")
    browser.click(f'{panel} [role="group"][aria-label="{group}"] > button:last-of-type')


def assert_fresh_caret(browser, text):
    wait_for(lambda: browser.command("/execute/sync", "POST", {"args": [text], "script": """
        const row = document.activeElement;
        const selection = getSelection();
        return !document.querySelector('#native-file-dialog').open &&
            row.matches('#core-rows [data-core-row]') && row.textContent === arguments[0] &&
            selection.isCollapsed && selection.anchorNode === row && selection.anchorOffset === 0;
    """}), f"restore focuses {text!r} with a fresh caret")


def check_changed_row_count(browser, base, source, downloads, document):
    from docx.oxml import OxmlElement
    from docx.oxml.ns import qn

    fixture = document()
    inserted = fixture.add_paragraph()

    def insert_mark(parent, id):
        mark = OxmlElement("w:ins")
        mark.set(qn("w:id"), str(id))
        mark.set(qn("w:author"), "Reviewer")
        parent.append(mark)
        return mark

    props = inserted._p.get_or_add_pPr()
    run_props = OxmlElement("w:rPr")
    props.append(run_props)
    insert_mark(run_props, 1)
    insertion = insert_mark(inserted._p, 2)
    run = OxmlElement("w:r")
    text = OxmlElement("w:t")
    text.text = "Tracked paragraph"
    run.append(text)
    insertion.append(run)
    survivor = "Last surviving paragraph"
    fixture.add_paragraph(survivor)
    fixture.save(source)

    browser.command("/url", "POST", {"url": f"{base}/"})
    wait_for_control(browser, "#core-open")
    picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
    browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
    wait_for(lambda: survivor in browser.evaluate("return document.querySelector('#page').innerText;"), "structural fixture loaded")
    browser.click("#core-open")
    wait_for(lambda: len(review_rows(browser)) == 2, "two working rows before tracked paragraph rejection")
    browser.evaluate("document.querySelector('[data-core-index=\"0\"]').focus();")
    browser.click("#docx-review-tab")
    writer_group(browser, "#docx-review-panel", "Comments & changes")
    details = '#docx-review-panel [role="group"][aria-label="Comments & changes"] details'
    browser.click(f"{details} > summary")
    reject = f"{details} li button:nth-of-type(2)"
    wait_for_control(browser, reject)
    assert browser.evaluate(f"return document.querySelector('{reject}').textContent.trim();") == "Reject change"
    browser.click(reject)
    wait_for(lambda: review_rows(browser) == [survivor], "real paragraph-mark rejection removes one row")
    file_action(browser, "#core-download")
    reduced = wait_for(lambda: downloaded_docx(downloads), "one-row working DOCX")
    reduced_bytes = reduced.read_bytes()
    reduced.unlink()
    browser.command("/window", "POST", {"handle": browser.command("/window")})

    restore_working_digest(browser, sha256(source.read_bytes()).hexdigest())
    wait_for(lambda: len(review_rows(browser)) == 2, "restored original two-row working projection")
    focus_source_row(browser, survivor, "surviving")
    restore_working_digest(browser, sha256(reduced_bytes).hexdigest())
    assert_fresh_caret(browser, survivor)
    assert review_rows(browser) == [survivor]
    file_action(browser, "#core-download")
    restored = wait_for(lambda: downloaded_docx(downloads), "restored one-row working DOCX")
    assert restored.read_bytes() == reduced_bytes
    print("PASS: row-count restore focuses the closest surviving index and exports exact bytes")


def smoke(browser, base, source, downloads, document):
    assert request_json(f"{base}/api/rewrite/status")["mode"] == "example", "Start the demo in offline mode"
    write_fixture(source, document)
    original = source.read_bytes()
    browser.command("/url", "POST", {"url": f"{base}/"})
    wait_for(
        lambda: browser.evaluate('return document.querySelector("#page")?.isContentEditable;'),
        "sample loaded",
    )
    picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
    browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})

    wait_for_control(browser, "#core-open")
    browser.click("#core-open")
    wait_for(lambda: review_rows(browser).count(DUPLICATE) >= 2, "duplicate rows in preserving mode")
    manual = review_and_download(browser, downloads, DUPLICATE, "old", "new")
    assert source.read_bytes() == original, "Source file changed during manual review"
    assert_preserved(source, manual, document, generated=False)
    manual_digest = sha256(manual.read_bytes()).hexdigest()
    manual.unlink()

    # Switching back to the typing surface and returning must not reopen
    # the original and silently erase the accepted formatting/review history.
    browser.click("#core-close")
    wait_for_control(browser, "#core-open")
    browser.click("#core-open")
    wait_for(lambda: "🌱 new" in review_rows(browser), "resumed accepted DOCX revision")

    generated = review_and_download(
        browser, downloads, CONCISE_TARGET, "in order to", "to", instruction="Make concise",
    )
    assert source.read_bytes() == original, "Source file changed during review"
    assert_preserved(source, generated, document, generated=True)
    generated_digest = sha256(generated.read_bytes()).hexdigest()
    generated.unlink()

    file_action(browser, "#download-original")
    original_download = wait_for(lambda: downloaded_docx(downloads), "completed original DOCX download")
    assert original_download.read_bytes() == original, "Original browser download differs from the upload"
    assert [p.text for p in document(original_download).paragraphs] == [
        TITLE, DUPLICATE, DUPLICATE, CONCISE_TARGET, BOLD,
    ]
    print("PASS: manual and offline-generated DOCX revisions match preview digests; package and original verified")
    original_download.unlink()
    check_session_history(browser, downloads, generated_digest, manual_digest, sha256(original).hexdigest())
    check_changed_row_count(browser, base, source.with_name("Tracked paragraph fixture.docx"), downloads, document)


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
    with tempfile.TemporaryDirectory(prefix="rocx-core-review-", dir=Path.home()) as scratch:
        root = Path(scratch)
        downloads = root / "downloads"
        downloads.mkdir()
        browser = Firefox(args.driver, downloads)
        try:
            smoke(browser, args.base_url.rstrip("/"), root / "Review fixture.docx", downloads, Document)
        finally:
            browser.command("", "DELETE")


if __name__ == "__main__":
    main()
