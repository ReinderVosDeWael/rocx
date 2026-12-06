#!/usr/bin/env python3
"""Check real LanguageTool corrections and stale results in headless Firefox.

Start the built editor configured for a running LanguageTool service and
start geckodriver, then run:
    .venv/bin/python tools/smoke_language_editor.py http://127.0.0.1:8000
"""

import argparse
import json
import tempfile
from pathlib import Path

from smoke_core_review import review_rows, wait_for_control
from smoke_editor_demo import CONTROL, ELEMENT, END, ENTER, Firefox, wait_for, writer_group


PANEL = "#text-review-panel [data-proofread]"
CORE_PANEL = ".core-review [data-proofread]"
CHECK = f"{PANEL} [data-proofread-check]"
STATUS = f"{PANEL} [data-proofread-status]"
RESULTS = f"{PANEL} [data-proofread-results]"
FIRST = "This is the first paragraph."
SECOND = "🌱 I definately agree. She go to school every day."
BASELINE = f"{FIRST}\n{SECOND}"


def smoke(browser, base):
    browser.command("/url", "POST", {"url": f"{base}/"})

    def text():
        return browser.evaluate("return document.querySelector('#page').innerText")

    def status():
        return browser.evaluate(f"return document.querySelector('{STATUS}').textContent")

    def matches():
        return browser.evaluate(f"""
            return Array.from(document.querySelectorAll('{RESULTS} mark'), mark => mark.textContent);
        """)

    def correction(original, replacement):
        index = browser.evaluate(f"""
            const buttons = Array.from(document.querySelectorAll('{RESULTS} button'));
            return buttons.findIndex(button =>
                button.closest('ul').parentElement.querySelector('mark').textContent === {json.dumps(original)}
                && button.textContent.trim() === {json.dumps(f'Apply correction: {replacement}')});
        """)
        if index == -1:
            return None
        browser.evaluate(f"document.querySelectorAll('{RESULTS} button')[{index}].dataset.smokeChoice = '{index}';")
        return f"{RESULTS} [data-smoke-choice='{index}']"

    wait_for(lambda: browser.evaluate("return document.querySelector('#page')?.isContentEditable"),
             "sample ready for editing")
    browser.click("#text-review-tab")
    writer_group(browser, "#text-review-panel", "Proofreading")
    browser.click(f"{PANEL} summary")

    def check():
        writer_group(browser, "#text-review-panel", "Proofreading")
        browser.click(CHECK)

    browser.click("#page")
    browser.keys("a", CONTROL)
    browser.keys(FIRST)
    browser.keys(ENTER)
    browser.evaluate(f"document.execCommand('insertText', false, {json.dumps(SECOND)});")
    assert text() == BASELINE
    assert not matches() and not status()
    assert browser.evaluate("""
        return !performance.getEntriesByType('resource').some(entry =>
            new URL(entry.name).pathname === '/api/language/check');
    """), "Opening proofreading and typing must not send the document"

    check()
    wait_for(lambda: "found" in status().lower() or "unavailable" in status().lower(), "real LanguageTool response")
    assert "unavailable" not in status().lower(), status()
    spelling = correction("definately", "definitely")
    assert spelling, f"Real spelling suggestion missing: {matches()!r}"
    assert correction("go", "goes") or correction("She go", "She goes"), \
        f"Real grammar suggestion missing: {matches()!r}"
    assert text() == BASELINE, "Checking must not edit the page"

    # Target is after both a browser-generated paragraph boundary and an astral glyph.
    browser.click(spelling)
    assert text() == BASELINE.replace("definately", "definitely"), (text(), status())
    assert not matches() and "Undo" in status()
    browser.keys("z", CONTROL)
    assert text() == BASELINE, "Native Undo did not restore the exact prior page"
    assert not matches(), "Undo resurrected stale diagnostics"

    # Delay only the browser transport to test out-of-order, literal and unavailable replies.
    browser.evaluate("""
        window.languageRequests = [];
        const send = window.fetch;
        window.fetch = (url, options) => {
            if (url !== '/api/language/check') return send(url, options);
            return new Promise(resolve => languageRequests.push({
                resolve, request: JSON.parse(options.body), signal: options.signal,
            }));
        };
        window.finishLanguageCheck = (index, length, ok = true) => {
            const {request, resolve} = languageRequests[index];
            resolve({ok, json: async () => ({language: request.language, matches: [{
                offset: request.text.indexOf('definately'), length,
                message: '<b>literal message</b>', replacements: ['<i>literal replacement</i>'],
            }]})});
        };
    """)
    check()
    browser.click("#page")
    browser.keys(END, CONTROL)
    browser.keys("!")
    browser.keys("z", CONTROL)
    assert text() == BASELINE
    assert browser.evaluate("return languageRequests[0].signal.aborted")
    browser.evaluate("finishLanguageCheck(0, 10)")
    assert not matches() and "Run the check again" in status(), status()

    check()
    check()
    assert browser.evaluate("return languageRequests[1].signal.aborted")
    browser.evaluate("finishLanguageCheck(2, 10); finishLanguageCheck(1, 2);")
    wait_for(lambda: matches() == ["definately"], "new result wins over delayed stale response")
    literal = correction("definately", "<i>literal replacement</i>")
    assert literal
    assert browser.evaluate(f"""
        const results = document.querySelector('{RESULTS}');
        return results.textContent.includes('<b>literal message</b>') && !results.querySelector('b, i');
    """), "A diagnostic or replacement was rendered as markup"
    browser.click(literal)
    assert text() == BASELINE.replace("definately", "<i>literal replacement</i>")
    assert browser.evaluate("return !document.querySelector('#page i')")
    browser.keys("z", CONTROL)
    assert text() == BASELINE

    browser.evaluate(f"""
        const select = document.querySelector('{PANEL} [data-proofread-language]');
        select.value = 'de-DE';
        select.dispatchEvent(new Event('change', {{bubbles: true}}));
    """)
    assert browser.evaluate("return languageRequests.length") == 3, "Changing language initiated a check"
    check()
    assert browser.evaluate("return languageRequests[3].request") == {"text": BASELINE, "language": "de-DE"}
    browser.evaluate("finishLanguageCheck(3, 0, false)")
    wait_for(lambda: "unavailable" in status().lower(), "truthful unavailable status")
    assert all(hint in status() for hint in ("operator", "LanguageTool service", "ROCX_LANGUAGETOOL_URL"))
    assert not matches() and text() == BASELINE
    print("PASS: Firefox real LanguageTool spelling and grammar, UTF-16 corrections, native Undo, stale replies, literal text, and unavailable service")


def smoke_preserving(browser, base, folder):
    from docx import Document

    browser.command("/url", "POST", {"url": f"{base}/"})
    source = folder / "Proofreading.docx"
    document = Document()
    document.add_paragraph(SECOND)
    document.add_paragraph(SECOND)
    document.save(source)
    wait_for_control(browser, "#core-open")
    picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
    browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
    wait_for(lambda: text_contains_fixture(browser), "fixture opened")
    browser.click("#core-open")
    wait_for(lambda: review_rows(browser) == [SECOND, SECOND], "two identical preserving rows")
    choice = f"{CORE_PANEL} [data-proofread-results] button"

    def open_second_row_suggestion():
        browser.click("#core-rows [data-core-index='1']")
        browser.click("#docx-review-tab")
        writer_group(browser, "#docx-review-panel", "Proofing")
        browser.click(f"{CORE_PANEL} summary")
        browser.click(f"{CORE_PANEL} [data-proofread-check]")
        wait_for(lambda: browser.evaluate(f"""
            const button = [...document.querySelectorAll({json.dumps(choice)})].find(button =>
                button.textContent.trim() === 'Preview correction: definitely');
            if (!button) return false;
            button.dataset.smokePreview = '';
            return true;
        """), "source-bound spelling suggestion")

    open_second_row_suggestion()
    # Make the server reject one proposal without changing the selected row.
    browser.evaluate("""
        const fetchLive = window.fetch;
        window.fetch = (url, options) => {
            if (url !== '/api/core/preview') return fetchLive(url, options);
            window.fetch = fetchLive;
            const body = {...JSON.parse(options.body), replacement: '\\n'};
            return fetchLive(url, {...options, body: JSON.stringify(body)});
        };
    """)
    browser.click(f"{choice}[data-smoke-preview]")
    try:
        wait_for(lambda: browser.evaluate(f"""
            const panel = document.querySelector({json.dumps(CORE_PANEL)});
            return panel.open && panel.getClientRects().length && panel.contains(document.activeElement) &&
                panel.querySelector('[data-proofread-status]').textContent.includes('Could not preview') &&
                !document.querySelector('#core-accept');
        """), "failed preview stays in the visible proofreading controls")
    except AssertionError as error:
        raise AssertionError(browser.evaluate(f"""
            const panel = document.querySelector({json.dumps(CORE_PANEL)});
            return {{open: panel?.open, visible: panel?.getClientRects().length,
                focus: document.activeElement.outerHTML.slice(0, 120),
                proofing: panel?.querySelector('[data-proofread-status]')?.textContent,
                status: document.querySelector('#core-status')?.textContent,
                accept: !!document.querySelector('#core-accept')}};
        """)) from error

    # A later successful reply must not reopen Replacement after the author
    # moves to a different source row while the request is in flight.
    browser.evaluate("""
        const fetchLive = window.fetch;
        window.fetch = async (url, options) => {
            if (url !== '/api/core/preview') return fetchLive(url, options);
            window.fetch = fetchLive;
            const response = await fetchLive(url, options);
            return new Promise(resolve => {
                window.releaseCorePreview = () => resolve(response);
                window.corePreviewSignal = options.signal;
            });
        };
    """)
    browser.click(f"{choice}[data-smoke-preview]")
    wait_for(lambda: browser.evaluate("return !!window.releaseCorePreview;"), "real preview response held")
    browser.click("#core-rows [data-core-index='0']")
    wait_for(lambda: browser.evaluate("return window.corePreviewSignal.aborted;"), "changed selection aborts preview")
    browser.evaluate("window.releaseCorePreview();")
    assert browser.evaluate("""
        return document.activeElement.matches('[data-core-index="0"]') &&
            !document.querySelector('#core-accept');
    """), "canceled preview stole focus or made Accept available"
    assert review_rows(browser) == [SECOND, SECOND]
    open_second_row_suggestion()

    browser.click(f"{choice}[data-smoke-preview]")
    wait_for_control(browser, "#core-accept")
    assert browser.evaluate("""
        return document.activeElement.id === 'core-preview-heading' &&
            !!document.activeElement.getClientRects().length &&
            document.activeElement.closest('[role=group]').getAttribute('aria-label') === 'Replacement' &&
            getSelection().toString() === 'definately';
    """), "preview did not hand off focus to the visible Replacement flyout"
    assert review_rows(browser) == [SECOND, SECOND], "Staging the correction modified the source"
    assert browser.evaluate("""
        return ['#core-before', '#core-after'].map(selector => document.querySelector(selector).textContent);
    """) == ["definately", "definitely"]
    for _ in range(18):
        if browser.evaluate("return document.activeElement.id === 'core-accept';"):
            break
        browser.keys("\ue004")  # Tab through the open Replacement controls.
    assert browser.evaluate("return document.activeElement.id === 'core-accept';")
    browser.keys(ENTER)
    wait_for(lambda: review_rows(browser) == [SECOND, SECOND.replace("definately", "definitely")],
             "acceptance edits only the selected source row")
    browser.click("#fmt-undo")
    wait_for(lambda: review_rows(browser) == [SECOND, SECOND], "preserving undo restores the source")
    print("PASS: Firefox LanguageTool source-bound preview, exact acceptance after astral text, and core Undo")


def text_contains_fixture(browser):
    return browser.evaluate(f"""
        return document.querySelector('#page').innerText.split('\\n').filter(
            line => line === {json.dumps(SECOND)}).length === 2;
    """)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base_url", help="running editor demo URL configured for a LanguageTool service")
    parser.add_argument("--driver", default="http://127.0.0.1:4444", help="geckodriver URL")
    parser.add_argument("--preserving", action="store_true", help="also check source-bound preview with the native binding")
    args = parser.parse_args()
    # Snap Firefox does not share the host's /tmp namespace.
    with tempfile.TemporaryDirectory(prefix="rocx-language-smoke-", dir=Path.home()) as folder:
        browser = Firefox(args.driver, Path(folder))
        try:
            smoke(browser, args.base_url.rstrip("/"))
            if args.preserving:
                smoke_preserving(browser, args.base_url.rstrip("/"), Path(folder))
        finally:
            browser.command("", "DELETE")


if __name__ == "__main__":
    main()
