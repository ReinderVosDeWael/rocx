"""Exercise the tabbed Writer workspace in Firefox with the native DOCX binding."""

import argparse
from base64 import b64decode
from pathlib import Path
import tempfile

from smoke_core_review import wait_for_control
from smoke_editor_demo import (
    CONTROL, ELEMENT, ENTER, Firefox, downloaded_docx, file_action, wait_for, wait_for_file_action,
)


TAB, ESCAPE, HOME, END, LEFT, RIGHT, DOWN, META, SHIFT = (
    "\ue004", "\ue00c", "\ue011", "\ue010", "\ue012", "\ue014", "\ue015", "\ue03d", "\ue008",
)
SELECTED = "Writer selected words"
PARAGRAPH = f"{SELECTED} in one supported paragraph."
MIXED = "Bold and plain."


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
    assert geometry == [True, "static", "static", True, 390], geometry


def sheet_origin(browser):
    return browser.evaluate("""
        const sheet = [...document.querySelectorAll('.sheet')].find(el => el.offsetWidth);
        const {left, top} = sheet.getBoundingClientRect();
        return [left + scrollX, top + scrollY];
    """)


def assert_stationary(browser, origin, action="ribbon action"):
    actual = sheet_origin(browser)
    assert all(abs(a - b) <= 1 for a, b in zip(actual, origin)), (action, origin, actual)


def header(browser, mode):
    chrome = browser.evaluate("""
        const header = document.querySelector('.app-bar');
        const quick = header.querySelector('[aria-label="Writer quick actions"]');
        return [header.querySelector('#title')?.value ?? header.querySelector('.file-name')?.textContent,
                [...quick.querySelectorAll(':scope > button')].filter(el => el.getClientRects().length)
                    .map(el => el.id)];
    """)
    assert chrome[0] and chrome[1] == (
        ["writer-open", "library-save", "fmt-undo"] if mode == "docx"
        else ["writer-open", "text-undo", "text-redo"]
    ), chrome
    return chrome


def screenshot(browser, evidence, frame, label):
    if evidence:
        # Capture just the fixed-size browsing context, not the desktop window.
        browser.command("/frame/parent", "POST", {})
        try:
            image = browser.command(f"/element/{frame[ELEMENT]}/screenshot")
            (evidence / f"after-{label}.png").write_bytes(b64decode(image))
        finally:
            browser.command("/frame", "POST", {"id": frame})


def tab_focus(browser, mode, tab):
    browser.evaluate(f"document.querySelector('#{mode}-{tab}-tab').focus({{preventScroll: true}});")


def file_menu(browser, mode, active_tab, labels, origin, evidence, frame):
    browser.evaluate("document.querySelector('#writer-file').focus({preventScroll: true});")
    browser.keys(ENTER)
    menu = browser.evaluate("""
        const trigger = document.activeElement.closest('[role=menu]');
        const button = document.querySelector('#writer-file');
        if (!trigger) return null;
        return [button.getAttribute('aria-expanded'), button.getAttribute('aria-haspopup'),
                button.getAttribute('role'), trigger.id === button.getAttribute('aria-controls'),
                [...trigger.querySelectorAll('[role=menuitem]')].map(item => item.textContent.trim())];
    """)
    assert menu and menu[:4] == ["true", "menu", None, True], menu
    items = menu[4]
    assert any(label.startswith("New ") for label in items), items
    assert any(label.startswith("Open DOCX") for label in items), items
    assert any(label.startswith("Open from library") for label in items), items
    assert any(label.startswith("Save ") for label in items) == (mode == "docx"), items
    assert any("Version history" in label for label in items) == (mode == "docx"), items
    assert any("text copy" in label.lower() for label in items) == (mode == "text"), items
    tab_state(browser, mode, active_tab, labels)
    assert_stationary(browser, origin)
    assert browser.evaluate("return scrollX;") == 0
    assert_narrow(browser)
    screenshot(browser, evidence, frame, f"{mode}-file-390")
    first = browser.evaluate("return document.activeElement.id;")
    browser.keys(DOWN)
    assert browser.evaluate("return document.activeElement.id;") != first
    browser.keys(HOME)
    assert browser.evaluate("return document.activeElement.id;") == first
    browser.keys(ESCAPE)
    assert browser.evaluate("""
        return document.activeElement.id === 'writer-file' &&
            document.activeElement.matches(':focus-visible') &&
            document.activeElement.getAttribute('aria-expanded') === 'false';
    """)
    tab_state(browser, mode, active_tab, labels)
    assert_stationary(browser, origin)


def refocus_frame(browser, frame):
    # Downloading can take focus out of the document in headless ESR.
    browser.command("/window", "POST", {"handle": browser.command("/window")})
    browser.command("/frame", "POST", {"id": frame})


def require_ribbon_focus(browser, frame):
    # ESR can retain activeElement in an inactive frame and even deliver key
    # events without running the native button activation. Check actual focus.
    if not browser.evaluate("return document.hasFocus();"):
        refocus_frame(browser, frame)
        wait_for(lambda: browser.evaluate("return document.hasFocus();"), "Writer frame has keyboard focus")


def bold_state(browser, expected):
    wait_for(lambda: browser.evaluate(
        "return document.querySelector('#fmt-bold').getAttribute('aria-pressed');"
    ) == expected, f"Bold aria-pressed={expected}")


def trace_ribbon_activation(browser):
    browser.evaluate("""
        window.stopWriterTrace?.();
        const records = window.writerTrace = [];
        const describe = element => {
            if (!element?.matches) return null;
            if (element.id) return `#${element.id}`;
            if (element.matches('.writer-group-trigger')) return element.textContent.trim();
            return element.tagName;
        };
        const record = details => {
            records.push({ ...details, hasFocus: document.hasFocus(),
                           active: describe(document.activeElement) });
            if (records.length > 48) records.shift();
        };
        const onEvent = event => record({
            type: event.type, key: event.key, target: describe(event.target),
            related: describe(event.relatedTarget), trusted: event.isTrusted,
            prevented: event.defaultPrevented,
        });
        const types = ['focusin', 'focusout', 'keydown', 'keyup', 'pointerdown', 'click'];
        for (const type of types) document.addEventListener(type, onEvent);
        for (const type of ['focus', 'blur']) window.addEventListener(type, onEvent);
        const observer = new MutationObserver(changes => {
            for (const change of changes) {
                if (!change.target.matches('.writer-group-trigger')) continue;
                record({ type: 'expanded', target: describe(change.target), from: change.oldValue,
                         to: change.target.getAttribute('aria-expanded') });
            }
        });
        observer.observe(document.querySelector('.writer-ribbon:not([hidden] *)'),
                         { subtree: true, attributes: true, attributeFilter: ['aria-expanded'],
                           attributeOldValue: true });
        window.stopWriterTrace = () => {
            observer.disconnect();
            for (const type of types) document.removeEventListener(type, onEvent);
            for (const type of ['focus', 'blur']) window.removeEventListener(type, onEvent);
        };
        record({ type: 'start' });
    """)


def narrow_group(browser, frame, mode, tab, label, origin):
    # Enter an actually collapsed group from the selected tab with native
    # keys. Focus the group trigger by tabbing, not by invoking app state.
    trace_ribbon_activation(browser)
    try:
        require_ribbon_focus(browser, frame)
        if browser.evaluate("return document.activeElement.id") != f"{mode}-{tab}-tab":
            tab_focus(browser, mode, tab)
        trigger = f"""
            const active = document.activeElement;
            return active.matches('.writer-group-trigger[aria-expanded="false"]') &&
                active.textContent.includes({label!r});
        """
        for _ in range(24):
            if browser.evaluate(trigger):
                break
            browser.keys(TAB)
        require_ribbon_focus(browser, frame)
        assert browser.evaluate(trigger), f"{label} collapsed at 390px and keyboard reachable"
        browser.keys(ENTER)
        group = browser.evaluate("""
            const button = document.activeElement;
            const group = document.getElementById(button.getAttribute('aria-controls'));
            return [button.getAttribute('aria-expanded'), group?.getAttribute('role'),
                    group?.getAttribute('aria-label'), !!group?.getClientRects().length];
        """)
        assert group == ["true", "group", label, True], group
    except AssertionError as error:
        trace = browser.evaluate("return window.writerTrace;")
        raise AssertionError(f"Keyboard activation of {mode}/{tab}/{label}: {error}; events: {trace}") from error
    finally:
        browser.evaluate("window.stopWriterTrace();")
    assert_stationary(browser, origin, f"open {label} group")
    assert_narrow(browser)


def tab_to(browser, selector, reverse=False):
    focused = f"return document.activeElement.matches({selector!r});"
    for _ in range(24):
        if browser.evaluate(focused):
            return
        browser.keys(TAB, SHIFT if reverse else None)
    raise AssertionError(f"{selector} not reached with {'Shift+Tab' if reverse else 'Tab'}")


def disabled_bold_reason(browser, expected):
    def applicable():
        return browser.evaluate(f"""
            const bold = document.querySelector('#fmt-bold');
            const help = document.getElementById(bold.getAttribute('aria-describedby'));
            return bold.disabled && !!help?.getClientRects().length &&
                new RegExp({expected!r}, 'i').test(help.textContent);
        """)
    wait_for(applicable, f"visible disabled reason matches {expected!r}")


def mixed_style(browser):
    assert browser.evaluate("""
        const row = [...document.querySelectorAll('#core-rows [data-core-row]')]
            .find(row => row.textContent === 'Bold and plain.');
        row.focus({preventScroll: true});
        const range = new Range();
        range.selectNodeContents(row);
        getSelection().removeAllRanges();
        getSelection().addRange(range);
        return getSelection().toString();
    """) == MIXED
    bold_state(browser, "mixed")
    for modifier, expected in [(CONTROL, "true"), (META, "false")]:
        browser.keys("b", modifier)
        bold_state(browser, expected)
        assert browser.evaluate("return getSelection().toString()") == MIXED
        actual = browser.evaluate("""
            const rows = [...document.querySelectorAll('#core-rows [data-core-row]')];
            return [...rows.find(row => row.textContent === 'Bold and plain.').querySelectorAll('strong')]
                .map(run => run.textContent).join('');
        """)
        assert actual == (MIXED if expected == "true" else ""), actual
    for expected in ["true", "mixed"]:
        browser.keys("z", CONTROL)
        bold_state(browser, expected)
    assert browser.evaluate("return document.querySelector('#fmt-undo').disabled")


def layout_orientation(browser, frame, source, downloads, document):
    origin = sheet_origin(browser)
    tab_focus(browser, "docx", "home")
    browser.keys(RIGHT * 2)
    narrow_group(browser, frame, "docx", "layout", "Pagination & page setup", origin)
    panel = "#docx-layout-panel"
    browser.click(f"{panel} .insert-tools > details > summary")
    assert_stationary(browser, origin)
    assert_narrow(browser)
    orientation = f'{panel} select:has(option[value="landscape"])'
    wait_for_control(browser, orientation)
    browser.click(f'{orientation} option[value="landscape"]')
    assert browser.evaluate(f"return document.querySelector({orientation!r}).value;") == "landscape"
    browser.click(f"{panel} form:has(select option[value=landscape]) button[type=submit]")
    wait_for_control(browser, "#fmt-undo")
    file_action(browser, "#core-download")
    output = wait_for(lambda: downloaded_docx(downloads), "page setup working revision")
    exported = document(output)
    assert exported.sections[0].page_width > exported.sections[0].page_height
    assert exported.sections[0].header.paragraphs[0].text == "Original header"
    assert [p.text for p in exported.paragraphs] == [PARAGRAPH, "Untouched paragraph.", MIXED]
    output.unlink()
    refocus_frame(browser, frame)
    browser.click("#fmt-undo")
    wait_for_file_action(browser, "#core-download")
    file_action(browser, "#core-download")
    restored = wait_for(lambda: downloaded_docx(downloads), "download after page setup undo")
    assert restored.read_bytes() == source.read_bytes()
    restored.unlink()


def uncertain_save(browser, source, downloads):
    # Delay only the save response: saving must be visible before the retry
    # prompt, and the request ID and revision must be identical when retried.
    # Do not write to any library configured on the editor under test.
    browser.evaluate("""
        const fetchLive = window.fetch;
        window.saveBodies = [];
        window.fetch = (url, options) => {
            if (url !== '/api/library/save') return fetchLive(url, options);
            saveBodies.push(options.body);
            return new Promise(resolve => {
                window.loseSaveResponse = () => resolve(new Response('{"error":"Save unavailable."}', {
                    status: 503, headers: {'Content-Type': 'application/json'},
                }));
            });
        };
    """)
    status = "return document.querySelector('#library-status').textContent;"
    assert "Not saved" in browser.evaluate(status)
    browser.click("#library-save")
    wait_for(lambda: "Saving" in browser.evaluate(status), "in-progress library save")
    browser.evaluate("loseSaveResponse();")
    wait_for(lambda: "Save not confirmed" in browser.evaluate(status), "unconfirmed library save")
    assert browser.evaluate("return document.querySelector('#library-save').textContent.trim();") == "Retry save"
    file_action(browser, "#file-save")
    wait_for(lambda: browser.evaluate("return saveBodies.length === 2 && saveBodies[0] === saveBodies[1];"),
             "File retry requests the identical revision and receipt")
    browser.evaluate("loseSaveResponse();")
    wait_for(lambda: "Save not confirmed" in browser.evaluate(status), "unconfirmed retry")
    file_action(browser, "#core-download")
    output = wait_for(lambda: downloaded_docx(downloads), "working DOCX after failed save")
    assert output.read_bytes() == source.read_bytes()
    assert "Save not confirmed" in browser.evaluate(status), "Download falsely cleared the failed-save state"


def smoke(browser, base, source, downloads, document, evidence=None):
    # Firefox may clamp desktop window widths to 500px. A real 390px
    # browsing context tests wrapping below that minimum on every runner.
    if evidence:
        browser.command("/window/rect", "POST", {"width": 800, "height": 900})
    # Use the same-origin parent so the frame remains a secure context and
    # can exercise the production library-save nonce generation.
    browser.command("/url", "POST", {"url": base})
    browser.command("/execute/sync", "POST", {"args": [base], "script": """
        document.getElementById('app').hidden = true;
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
    text_header = header(browser, "text")
    origin = sheet_origin(browser)
    screenshot(browser, evidence, frame, "text-home-390")
    file_menu(browser, "text", "Home", text_labels, origin, evidence, frame)
    tab_focus(browser, "text", "home")
    browser.keys(LEFT)
    tab_state(browser, "text", "View", text_labels)
    assert header(browser, "text") == text_header
    assert browser.evaluate("return document.activeElement.id") == "text-view-tab"
    browser.keys(TAB)
    assert browser.evaluate("return document.activeElement.id") == "text-view-panel"
    assert_narrow(browser)
    assert_stationary(browser, origin)

    fixture = document()
    fixture.add_paragraph(PARAGRAPH)
    fixture.add_paragraph("Untouched paragraph.")
    mixed = fixture.add_paragraph()
    mixed.add_run("Bold").bold = True
    mixed.add_run(" and plain.")
    fixture.sections[0].header.paragraphs[0].text = "Original header"
    fixture.save(source)
    picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
    browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
    wait_for(lambda: PARAGRAPH in browser.evaluate("return document.querySelector('#page').innerText;"), "uploaded text")
    browser.click("#core-open")
    wait_for_control(browser, "#docx-home-tab")
    labels = ["Home", "Insert", "Layout", "Review", "View"]
    tab_state(browser, "docx", "Home", labels)
    native_header = header(browser, "docx")
    origin = sheet_origin(browser)
    assert_narrow(browser)
    screenshot(browser, evidence, frame, "docx-home-390")
    assert browser.evaluate("return document.title.includes('Writer example');")
    file_menu(browser, "docx", "Home", labels, origin, evidence, frame)
    narrow_group(browser, frame, "docx", "home", "Font", origin)
    disabled_bold_reason(browser, "select|focus")
    browser.keys(ESCAPE)
    tab_to(browser, '[data-core-index="0"]')
    tab_to(browser, "#docx-home-tab", reverse=True)
    narrow_group(browser, frame, "docx", "home", "Font", origin)
    disabled_bold_reason(browser, "caret")
    browser.keys(ESCAPE)
    tab_to(browser, '[data-core-index="0"]')
    # Gecko can extend a selection from the focused paragraph without
    # enabling browser-wide caret browsing. All selection and navigation here
    # use trusted keyboard events, not a range installed by the harness.
    browser.keys(RIGHT * len(SELECTED), SHIFT)
    typed_selection = browser.evaluate("return getSelection().toString();")
    assert typed_selection == SELECTED, typed_selection
    tab_to(browser, "#docx-home-tab", reverse=True)
    browser.keys(RIGHT)
    tab_state(browser, "docx", "Insert", labels)
    assert_narrow(browser)
    assert_stationary(browser, origin)
    browser.keys(RIGHT)
    tab_state(browser, "docx", "Layout", labels)
    assert_narrow(browser)
    assert_stationary(browser, origin)
    browser.keys(RIGHT)
    tab_state(browser, "docx", "Review", labels)
    assert_narrow(browser)
    assert_stationary(browser, origin)
    assert browser.evaluate("return getSelection().toString()") == SELECTED
    browser.keys(END)
    tab_state(browser, "docx", "View", labels)
    assert header(browser, "docx") == native_header
    assert_narrow(browser)
    assert_stationary(browser, origin)
    browser.keys(HOME)
    tab_state(browser, "docx", "Home", labels)
    assert browser.evaluate("return document.activeElement.matches('#docx-home-tab:focus-visible')")
    assert browser.evaluate("return getSelection().toString()") == SELECTED
    narrow_group(browser, frame, "docx", "home", "Font", origin)
    # Walk the actual ribbon, without assuming a fixed count of focusable
    # controls before Bold when supported commands change by context.
    tab_to(browser, "#fmt-bold")
    bold_state(browser, "false")
    browser.keys(" ")
    wait_for(lambda: browser.evaluate("return document.querySelector('#core-rows strong')?.textContent;") ==
             SELECTED, "selected words bolded from keyboard")
    bold_state(browser, "true")
    wait_for(lambda: browser.evaluate("return document.activeElement.dataset.coreIndex === '0';"),
              "focus returns to the edited paragraph")
    assert browser.evaluate("""
        const font = document.querySelector('#fmt-bold').closest('.writer-group');
        const trigger = font.querySelector('.writer-group-trigger');
        return trigger.getAttribute('aria-expanded') === 'false' &&
            !document.getElementById(trigger.getAttribute('aria-controls')).getClientRects().length;
    """), "Font flyout closes when Bold returns focus to the paragraph"
    browser.keys(ESCAPE)
    assert browser.evaluate("""
        return document.activeElement.dataset.coreIndex === '0' && getSelection().toString() ===
            document.querySelector('[data-core-index="0"] strong').textContent;
    """), "Escape must not take focus or selection back from the edited paragraph"
    file_menu(browser, "docx", "Home", labels, sheet_origin(browser), None, frame)
    assert browser.evaluate("return getSelection().toString()") == SELECTED
    file_action(browser, "#core-download")
    output = wait_for(lambda: downloaded_docx(downloads), "formatted DOCX")
    edited = document(output)
    assert [(run.text, bool(run.bold)) for run in edited.paragraphs[0].runs] == [
        (SELECTED, True), (" in one supported paragraph.", False),
    ]
    assert edited.paragraphs[1].text == "Untouched paragraph."
    assert edited.sections[0].header.paragraphs[0].text == "Original header"
    formatted_bytes = output.read_bytes()
    assert "not saved" in browser.evaluate("return document.querySelector('#library-status').textContent.toLowerCase()")
    output.unlink()
    refocus_frame(browser, frame)
    tab_focus(browser, "docx", "home")
    browser.keys(END)
    narrow_group(browser, frame, "docx", "view", "Display", sheet_origin(browser))
    browser.click('#workspace-tools button[aria-label="Zoom in"]')
    browser.click('#workspace-tools button[aria-label="Zoom in"] + button')
    assert browser.evaluate("return getSelection().toString()") == SELECTED
    browser.click('[aria-controls="docx-commands"]')
    assert browser.evaluate("return document.querySelector('#docx-commands').hidden;")
    browser.click('[aria-controls="docx-commands"]')
    tab_state(browser, "docx", "View", labels)
    file_action(browser, "#core-download")
    viewed = wait_for(lambda: downloaded_docx(downloads), "download after view commands")
    assert viewed.read_bytes() == formatted_bytes, "View mutated the working revision"
    viewed.unlink()
    refocus_frame(browser, frame)
    tab_focus(browser, "docx", "view")
    browser.keys(HOME)
    wait_for_control(browser, "#fmt-undo")
    browser.evaluate("document.querySelector('#fmt-undo').focus();")
    assert browser.evaluate("return document.activeElement.id") == "fmt-undo"
    browser.keys(" ")
    wait_for(lambda: browser.evaluate("""
        return document.querySelector('#fmt-undo').disabled &&
            !document.querySelector('[data-core-index="0"] strong');
    """), "keyboard undo")
    assert browser.evaluate("return getSelection().toString()") == SELECTED
    file_action(browser, "#core-download")
    undone = wait_for(lambda: downloaded_docx(downloads), "download after undo")
    assert undone.read_bytes() == source.read_bytes()
    undone.unlink()

    refocus_frame(browser, frame)
    origin = sheet_origin(browser)
    narrow_group(browser, frame, "docx", "home", "Paragraph", origin)
    browser.click("#paragraph-edit")
    wait_for_control(browser, "#paragraph-draft")
    browser.keys("a", CONTROL)
    browser.keys("A retained draft.")
    before_switch = browser.evaluate("return document.querySelector('#paragraph-draft').value;")
    assert before_switch == "A retained draft."
    # Opening the draft can introduce a scrollbar and wrap the header. Check
    # ribbon actions against the typed draft, not the pre-draft layout.
    draft_origin = sheet_origin(browser)
    tab_focus(browser, "docx", "home")
    assert_stationary(browser, draft_origin, "focus Home with drafted text")
    for tab in ("Insert", "Layout", "Review"):
        browser.keys(RIGHT)
        tab_state(browser, "docx", tab, labels)
        assert_stationary(browser, draft_origin, f"switch to {tab} with drafted text")
        assert_narrow(browser)
    assert browser.evaluate("return document.querySelector('#core-stage').disabled")
    browser.keys(HOME)
    tab_state(browser, "docx", "Home", labels)
    assert_stationary(browser, draft_origin, "switch to Home with drafted text")
    assert browser.evaluate("return document.querySelector('#paragraph-draft').value;") == before_switch
    narrow_group(browser, frame, "docx", "home", "Font", draft_origin)
    disabled_bold_reason(browser, "apply or cancel|draft")
    browser.click("#paragraph-cancel")
    assert browser.evaluate("return document.querySelector('[data-core-index=\"0\"]').textContent;") == PARAGRAPH
    mixed_style(browser)
    file_action(browser, "#core-download")
    restored = wait_for(lambda: downloaded_docx(downloads), "download after mixed-style undos")
    assert restored.read_bytes() == source.read_bytes()
    restored.unlink()
    refocus_frame(browser, frame)
    layout_orientation(browser, frame, source, downloads, document)
    refocus_frame(browser, frame)
    uncertain_save(browser, source, downloads)


def main():
    from docx import Document

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base")
    parser.add_argument("--driver", default="http://127.0.0.1:4444")
    parser.add_argument("--evidence", type=Path, help="Capture screenshots in this directory")
    args = parser.parse_args()
    if args.evidence:
        args.evidence.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="rocx-writer-smoke-", dir=Path.home()) as root:
        source, downloads = Path(root) / "Writer example.docx", Path(root) / "downloads"
        downloads.mkdir()
        browser = Firefox(args.driver, downloads)
        try:
            smoke(browser, args.base.rstrip("/"), source, downloads, Document, args.evidence)
        finally:
            browser.command("", "DELETE")
    print("PASS: Firefox Writer at 390px, File and ribbon keyboard/focus, mixed Bold, Layout, stable View bytes, exact Undo")


if __name__ == "__main__":
    main()
