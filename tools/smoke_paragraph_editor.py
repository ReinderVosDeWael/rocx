#!/usr/bin/env python3
"""Smoke-test DOCX paragraph formatting and tracked review in headless Firefox.

Start the compiled editor demo with the native rocx Python binding and
geckodriver on port 4444. Then run:
    .venv/bin/python tools/smoke_paragraph_editor.py http://127.0.0.1:8000

Requires Firefox, geckodriver, and python-docx. No live provider is needed.
"""

import argparse
from copy import deepcopy
from hashlib import sha256
from pathlib import Path
import tempfile
from zipfile import ZipFile

from smoke_core_review import review_rows, select_target, wait_for_control
from smoke_editor_demo import (
    CONTROL, ELEMENT, Firefox, downloaded_docx, file_action, wait_for, wait_for_file_action, writer_group,
)


STYLE = "Pilot Callout"
FORMAT_TARGET = "Format this paragraph."
OLD = "Review the draft."
NEW = "Review the final report."
AUTHOR = "Firefox Reviewer"
BOLD = "Keep this bold."
CELL = "Keep the table."
HEADER = "Keep the header."
BEFORE_PT, AFTER_PT, LINE = 9, 15, 1.5
MAIN = "word/document.xml"
NS = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
W = f"{{{NS['w']}}}"


def write_fixture(path, document):
    from docx.enum.style import WD_STYLE_TYPE
    from docx.enum.text import WD_ALIGN_PARAGRAPH
    from docx.shared import Pt

    fixture = document()
    style = fixture.styles.add_style(STYLE, WD_STYLE_TYPE.PARAGRAPH)
    style.base_style = fixture.styles["Normal"]
    style.font.italic = True
    paragraph = fixture.add_paragraph(FORMAT_TARGET)
    paragraph.alignment = WD_ALIGN_PARAGRAPH.RIGHT
    paragraph.paragraph_format.space_before = Pt(3)
    paragraph.paragraph_format.space_after = Pt(4)
    paragraph.paragraph_format.line_spacing = 1.0
    fixture.add_table(rows=1, cols=1).cell(0, 0).text = CELL
    fixture.add_paragraph(OLD)  # The tracked replacement selects this entire plain run.
    fixture.add_paragraph().add_run(BOLD).bold = True
    fixture.sections[0].header.paragraphs[0].text = HEADER
    fixture.save(path)
    return style.style_id


def main_parts(source, output):
    from lxml import etree  # Installed with python-docx.

    with ZipFile(source) as before, ZipFile(output) as after:
        assert sorted(before.namelist()) == sorted(after.namelist()), "DOCX package members changed"
        for name in before.namelist():
            if name != MAIN:
                assert before.read(name) == after.read(name), f"Unexpected change to {name}"
        return etree.fromstring(before.read(MAIN)), etree.fromstring(after.read(MAIN))


def assert_main_matches(expected, actual):
    from lxml import etree

    assert etree.tostring(actual, method="c14n", exclusive=True) == etree.tostring(
        expected, method="c14n", exclusive=True,
    ), "Main-part markup changed outside the intended edit"


def assert_unrelated_content(document):
    from docx.enum.text import WD_ALIGN_PARAGRAPH

    target, _, witness = document.paragraphs
    assert target.text == FORMAT_TARGET
    assert target.alignment == WD_ALIGN_PARAGRAPH.RIGHT
    assert witness.text == BOLD and witness.runs[0].bold is True
    assert document.tables[0].cell(0, 0).text == CELL
    assert document.sections[0].header.paragraphs[0].text == HEADER


def assert_formatting(source, output, document, style_id):
    from docx.enum.text import WD_LINE_SPACING
    from lxml import etree

    edited = document(output)
    assert_unrelated_content(edited)
    target, tracked, _ = edited.paragraphs
    assert tracked.text == OLD
    assert (target.style.name, target.style.style_id) == (STYLE, style_id)
    assert target.style.font.italic is True
    fmt = target.paragraph_format
    assert (fmt.space_before.pt, fmt.space_after.pt) == (BEFORE_PT, AFTER_PT)
    assert fmt.line_spacing == LINE and fmt.line_spacing_rule == WD_LINE_SPACING.ONE_POINT_FIVE

    expected, actual = main_parts(source, output)
    # Build only the expected changes in the original main part.
    path = "./w:body/w:p[1]/w:pPr"
    props = expected.find(path, NS)
    style = etree.Element(W + "pStyle", {W + "val": style_id})
    props.insert(0, style)
    spacing = props.find("w:spacing", NS)
    spacing.attrib.update({
        W + "before": str(BEFORE_PT * 20),
        W + "after": str(AFTER_PT * 20),
        W + "line": str(round(LINE * 240)),
        W + "lineRule": "auto",
    })
    assert_main_matches(expected, actual)


def assert_tracking(source, output, document):
    assert_unrelated_content(document(output))
    expected, actual = main_parts(source, output)
    path = "./w:body/w:p[2]"  # The intervening table is not a direct paragraph.
    source_run, = expected.find(path, NS)
    source_text, = source_run
    assert (source_run.tag, source_text.tag, source_text.text) == (W + "r", W + "t", OLD), (
        "The tracked fixture must contain exactly one plain text run"
    )
    target = actual.find(path, NS)
    deletion, = target.findall("w:del", NS)
    insertion, = target.findall("w:ins", NS)
    for revision, tag, text in ((deletion, "delText", OLD), (insertion, "t", NEW)):
        payload, = revision.findall(f"w:r/w:{tag}", NS)
        assert payload.text == text, f"Unexpected tracked {tag}: {payload.text!r}"
        assert revision.get(W + "author") == AUTHOR, "Wrong tracked revision author"
    assert deletion.get(W + "id") is not None and insertion.get(W + "id") is not None
    assert deletion.get(W + "id") != insertion.get(W + "id"), "Revision IDs must be distinct"
    assert not target.findall("w:r/w:t", NS), "Replacement was also written as untracked text"
    # python-docx does not expose revision ranges as ordinary runs. Compare
    # the raw package after restoring the replaced run to its original form.
    target.replace(deletion, deepcopy(source_run))
    target.remove(insertion)
    assert_main_matches(expected, actual)


def open_preserving(browser, base, source):
    browser.command("/url", "POST", {"url": f"{base}/"})
    wait_for(
        lambda: browser.evaluate('return document.querySelector("#page")?.isContentEditable;'),
        "sample loaded",
    )
    picker = browser.command("/element", "POST", {"using": "css selector", "value": "input[type=file]"})
    browser.command(f"/element/{picker[ELEMENT]}/value", "POST", {"text": str(source)})
    wait_for_control(browser, "#core-open")
    browser.click("#core-open")
    wait_for(lambda: {FORMAT_TARGET, OLD, BOLD} <= set(review_rows(browser)), "uploaded preserving rows")


def select_option(browser, selector, value):
    wait_for_control(browser, f"{selector}:enabled")  # Account for a disabled fieldset.
    browser.click(f'{selector} option[value="{value}"]')


def fill(browser, selector, value):
    wait_for_control(browser, f"{selector}:enabled")
    browser.click(selector)
    browser.keys("a", CONTROL)
    browser.keys(str(value))


def download(browser, downloads):
    file_action(browser, "#core-download")
    return wait_for(lambda: downloaded_docx(downloads), "completed preserving DOCX download")


def format_paragraph(browser, downloads, style_id):
    writer_group(browser, "#docx-home-panel", "Styles")
    browser.click('#docx-home-panel [aria-label="Styles"] details > summary')
    # Use a DOM caret rather than guessing a pointer offset inside a read-only row.
    def place_caret():
        assert browser.command("/execute/sync", "POST", {"args": [FORMAT_TARGET], "script": """
            const row = Array.from(document.querySelectorAll('#core-rows [data-core-row]'))
                .find(row => row.textContent === arguments[0]);
            if (!row) return false;
            document.getSelection().collapse(row, 0);
            return true;
        """})

    place_caret()
    select_option(browser, "#para-style", style_id)
    wait_for_file_action(browser, "#core-download")  # The style action commits a native revision.
    browser.click("#docx-layout-tab")
    place_caret()
    writer_group(browser, "#docx-layout-panel", "Paragraph layout")
    browser.click('#docx-layout-panel [aria-label="Paragraph layout"] details > summary')
    fill(browser, "#para-space-before", BEFORE_PT)
    fill(browser, "#para-space-after", AFTER_PT)
    wait_for_control(browser, "#para-apply-spacing:enabled")
    browser.click("#para-apply-spacing")
    wait_for_file_action(browser, "#core-download")
    browser.click("#docx-home-tab")
    place_caret()
    writer_group(browser, "#docx-home-panel", "Paragraph")
    browser.click("#docx-home-panel details:has(#para-line) > summary")
    select_option(browser, "#para-line", LINE)
    wait_for_control(browser, "#para-apply-line:enabled")
    browser.click("#para-apply-line")
    return download(browser, downloads)


def track_replacement(browser, downloads):
    browser.click("#docx-review-tab")
    before_rows = review_rows(browser)
    assert before_rows.count(OLD) == 1, "Expected one separate tracked target paragraph"
    assert select_target(browser, OLD, OLD) == OLD, "Could not select the entire plain text run"
    writer_group(browser, "#docx-review-panel", "Replacement")
    wait_for_control(browser, "#core-stage")
    browser.click("#core-stage")
    wait_for_control(browser, "#core-track")
    browser.click("#core-track")
    fill(browser, "#core-author", AUTHOR)
    fill(browser, "#core-replacement", NEW)
    wait_for_control(browser, "#core-preview")
    browser.click("#core-preview")
    wait_for_control(browser, "#core-accept")
    before, after, digest = browser.evaluate("""
        return ["#core-before", "#core-after", "#core-output-sha256"]
            .map(selector => document.querySelector(selector)?.textContent);
    """)
    assert (before, after) == (OLD, NEW), f"Unexpected tracked preview: {before!r} → {after!r}"
    assert review_rows(browser) == before_rows, "Preview edited the open document before acceptance"
    browser.click("#core-accept")
    output = download(browser, downloads)
    assert sha256(output.read_bytes()).hexdigest() == digest, "Download differs from tracked preview"
    return output


def smoke(browser, base, source, downloads, document):
    style_id = write_fixture(source, document)
    original = source.read_bytes()
    open_preserving(browser, base, source)
    formatted = format_paragraph(browser, downloads, style_id)
    assert_formatting(source, formatted, document, style_id)
    formatted.unlink()
    print("PASS: custom paragraph style and spacing exported; unrelated DOCX content preserved")

    open_preserving(browser, base, source)
    tracked = track_replacement(browser, downloads)
    assert_tracking(source, tracked, document)
    assert source.read_bytes() == original, "Original upload changed on disk"
    print("PASS: accepted tracked replacement exported with attributed insertion and deletion")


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
    with tempfile.TemporaryDirectory(prefix="rocx-paragraph-editor-", dir=Path.home()) as scratch:
        root = Path(scratch)
        downloads = root / "downloads"
        downloads.mkdir()
        browser = Firefox(args.driver, downloads)
        try:
            smoke(browser, args.base_url.rstrip("/"), root / "Paragraph fixture.docx", downloads, Document)
        finally:
            browser.command("", "DELETE")


if __name__ == "__main__":
    main()
