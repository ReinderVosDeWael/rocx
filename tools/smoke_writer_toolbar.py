"""Exercise the tabbed Writer workspace in Firefox with the native DOCX binding."""

import argparse
from pathlib import Path
import tempfile

from smoke_core_review import select_target, wait_for_control
from smoke_editor_demo import CONTROL, ELEMENT, Firefox, downloaded_docx, wait_for


TAB, HOME, END, LEFT, RIGHT = "\ue004", "\ue011", "\ue010", "\ue012", "\ue014"
SELECTED = "selected words"
PARAGRAPH = f"Writer {SELECTED} in one supported paragraph."


def tab_state(browser, mode, expected, labels):
    actual = browser.evaluate(f"""
        const tabs = [...document.querySelectorAll('[role=tab][id^="{mode}-"]')];
        return tabs.map(tab => {{
            const panel = document.getElementById(tab.getAttribute('aria-controls'));
            return [tab.textContent.trim(), tab.getAttribute('aria-selected'), tab.tabIndex,
                    panel.getAttribute('aria-labelledby') === tab.id, panel.hidden];
        }});
    """)
    assert actual == [
        [label, str(label == expected).lower(), 0 if label == expected else -1, True, label != expected]
        for label in labels
    ], actual


def assert_narrow(browser):
    geometry = browser.evaluate("""
        const ribbon = [...document.querySelectorAll('.writer-ribbon')].find(el => el.offsetWidth);
        const sheet = [...document.querySelectorAll('.sheet')].find(el => el.offsetWidth);
        return [document.documentElement.scrollWidth <= innerWidth,
                getComputedStyle(ribbon).position, getComputedStyle(ribbon.parentElement).position,
                sheet.getBoundingClientRect().top >= ribbon.getBoundingClientRect().bottom,
                innerWidth];
    """)
    assert geometry[:4] == [True, "static", "static", True] and geometry[4] <= 430, geometry


def smoke(browser, base, source, downloads, document):
    # Firefox may clamp desktop window widths to 500px. A real 390px
    # browsing context tests wrapping below that minimum on every runner.
    browser.command("/url", "POST", {"url": "about:blank"})
    browser.command("/execute/sync", "POST", {"args": [base], "script": """
        const frame = document.createElement('iframe');
        frame.style.cssText = 'display:block;width:390px;height:720px;border:0';
        frame.src = arguments[0];
        document.body.append(frame);
    """})
    frame = browser.command("/element", "POST", {"using": "css selector", "value": "iframe"})
    browser.command("/frame", "POST", {"id": frame})
    wait_for_control(browser, "#core-open")
    text_labels = ["Home", "Review", "View"]
    tab_state(browser, "text", "Home", text_labels)
    browser.click("#text-home-tab")
    browser.keys(LEFT)
    tab_state(browser, "text", "View", text_labels)
    assert browser.evaluate("return document.activeElement.id") == "text-view-tab"
    browser.keys(TAB)
    assert browser.evaluate("return document.activeElement.id") == "text-view-panel"
    assert_narrow(browser)

    fixture = document()
    fixture.add_paragraph(PARAGRAPH)
    fixture.add_paragraph("Untouched paragraph.")
    fixture.sections[0].header.paragraphs[0].text = "Original header"
    fixture.save(source)
    picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
    browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
    wait_for(lambda: PARAGRAPH in browser.evaluate("return document.querySelector('#page').innerText;"), "uploaded text")
    browser.click("#core-open")
    wait_for_control(browser, "#docx-home-tab")
    labels = ["Home", "Insert", "Review", "View"]
    assert_narrow(browser)
    assert select_target(browser, PARAGRAPH, SELECTED) == SELECTED
    # Enter the toolbar without changing the DOCX selection. Subsequent tab
    # movement, formatting and undo use trusted WebDriver key events only.
    browser.evaluate("document.querySelector('#docx-home-tab').focus();")
    browser.keys(RIGHT)
    tab_state(browser, "docx", "Insert", labels)
    assert_narrow(browser)
    browser.keys(RIGHT)
    tab_state(browser, "docx", "Review", labels)
    assert_narrow(browser)
    browser.keys(END)
    tab_state(browser, "docx", "View", labels)
    browser.keys(HOME)
    tab_state(browser, "docx", "Home", labels)
    assert browser.evaluate("return document.activeElement.matches('#docx-home-tab:focus-visible')")
    assert browser.evaluate("return getSelection().toString()") == SELECTED
    browser.keys(TAB * 3)
    assert browser.evaluate("return document.activeElement.id") == "fmt-bold"
    browser.keys(" ")
    wait_for(lambda: browser.evaluate("return document.querySelector('#core-rows strong')?.textContent;") ==
             SELECTED, "selected words bolded from keyboard")
    browser.click("#core-download")
    output = wait_for(lambda: downloaded_docx(downloads), "formatted DOCX")
    edited = document(output)
    assert [(run.text, bool(run.bold)) for run in edited.paragraphs[0].runs] == [
        ("Writer ", False), (SELECTED, True), (" in one supported paragraph.", False),
    ]
    assert edited.paragraphs[1].text == "Untouched paragraph."
    assert edited.sections[0].header.paragraphs[0].text == "Original header"
    output.unlink()
    # Downloading can take focus out of the document in headless ESR.
    # Reactivate the existing window and return to the same frame.
    browser.command("/window", "POST", {"handle": browser.command("/window")})
    browser.command("/frame", "POST", {"id": frame})
    wait_for_control(browser, "#fmt-undo")
    browser.evaluate("document.querySelector('#fmt-undo').focus();")
    assert browser.evaluate("return document.activeElement.id") == "fmt-undo"
    browser.keys(" ")
    wait_for(lambda: browser.evaluate("""
        return document.querySelector('#fmt-undo').disabled && !document.querySelector('#core-rows strong');
    """), "keyboard undo")
    assert browser.evaluate("return getSelection().toString()") == SELECTED
    browser.click("#core-download")
    undone = wait_for(lambda: downloaded_docx(downloads), "download after undo")
    assert undone.read_bytes() == source.read_bytes()

    browser.click("#paragraph-edit")
    wait_for_control(browser, "#paragraph-draft")
    browser.keys("a", CONTROL)
    browser.keys("A retained draft.")
    before_switch = browser.evaluate("return document.querySelector('#paragraph-draft').value;")
    assert before_switch == "A retained draft."
    browser.click("#docx-home-tab")
    browser.keys(RIGHT + RIGHT)
    assert browser.evaluate("return document.querySelector('#core-stage').disabled")
    browser.keys(HOME)
    assert browser.evaluate("return document.querySelector('#paragraph-draft').value;") == before_switch
    browser.click("#paragraph-cancel")
    assert browser.evaluate("return document.querySelector('[data-core-index=\"0\"]').textContent;") == PARAGRAPH


def main():
    from docx import Document

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base")
    parser.add_argument("--driver", default="http://127.0.0.1:4444")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="rocx-writer-smoke-", dir=Path.home()) as root:
        source, downloads = Path(root) / "Writer example.docx", Path(root) / "downloads"
        downloads.mkdir()
        browser = Firefox(args.driver, downloads)
        try:
            smoke(browser, args.base.rstrip("/"), source, downloads, Document)
        finally:
            browser.command("", "DELETE")
    print("Firefox Writer toolbar: narrow layout, keyboard tabs, selected DOCX edit/undo and retained draft")


if __name__ == "__main__":
    main()
