"""Generate ordinary stored text in unbound inline text and drop-down controls."""
import argparse
import json
import re
import subprocess
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_keep_next import base_document, deterministic_docx

FIXTURES = {
    "physical-inline-plain-text-control.docx": "Original",
    "physical-inline-plain-text-control-alt.docx": "Alternate",
}
DROPDOWNS = {
    "physical-inline-dropdown-control.docx": ("Other", "Alpha Delta"),
    "physical-inline-dropdown-control-alt.docx": ("Unused", "Alpha Delta"),
    "physical-inline-dropdown-control-stale.docx": ("Other", "Stale cache"),
}
LOCKED = "physical-inline-locked-text-control.docx"
BOLD = "physical-inline-locked-text-control-bold.docx"


def generate(tag, other=None, cached="Alpha Delta", *, locked=False, bold=False):
    title = "Inline plain-text control (#145)" if other is None else "Inline drop-down control (#54)"
    doc = base_document(title)
    paragraph = doc.add_paragraph("See ")
    wrapper = OxmlElement("w:sdt")
    props = OxmlElement("w:sdtPr")
    for name, value in (("alias", "Stored text"), ("tag", tag), ("id", "9")):
        prop = OxmlElement(f"w:{name}")
        prop.set(qn("w:val"), value)
        props.append(prop)
    if locked:
        lock = OxmlElement("w:lock")
        lock.set(qn("w:val"), "sdtLocked")
        props.append(lock)
    if other is None:
        props.append(OxmlElement("w:text"))
    else:
        choices = OxmlElement("w:dropDownList")
        choices.set(qn("w:lastValue"), "selected")
        for label, value in (("Alpha Delta", "selected"), (other, "other")):
            item = OxmlElement("w:listItem")
            item.set(qn("w:displayText"), label)
            item.set(qn("w:value"), value)
            choices.append(item)
        props.append(choices)
    content = OxmlElement("w:sdtContent")
    run = paragraph.add_run(cached)
    if bold:
        run.bold = True
        run._r.find("w:rPr/w:b", run._r.nsmap).set(qn("w:val"), "1")
    content.append(run._r)
    wrapper.append(props)
    wrapper.append(content)
    paragraph._p.append(wrapper)
    paragraph.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def verify_pair(original, alternate, old_xml, new_xml):
    with ZipFile(BytesIO(original)) as old, ZipFile(BytesIO(alternate)) as new:
        main = "word/document.xml"
        assert old.namelist() == new.namelist()
        assert {part for part in old.namelist() if old.read(part) != new.read(part)} == {main}
        assert old.read(main).replace(old_xml, new_xml) == new.read(main)


def verify():
    fixtures = {name: generate(tag) for name, tag in FIXTURES.items()}
    for name, tag in FIXTURES.items():
        paragraph, after = Document(BytesIO(fixtures[name])).paragraphs
        assert after.text == "After"
        control, = paragraph._p.xpath("./w:sdt")
        assert control.find(f"{qn('w:sdtPr')}/{qn('w:tag')}").get(qn("w:val")) == tag
        assert control.find(f"{qn('w:sdtPr')}/{qn('w:text')}") is not None
        assert control.find(f"{qn('w:sdtContent')}/{qn('w:r')}/{qn('w:t')}").text == "Alpha Delta"
    original, alternate = fixtures.values()
    verify_pair(original, alternate, b'<w:tag w:val="Original"/>', b'<w:tag w:val="Alternate"/>')
    dropdowns = {name: generate("Status", *spec) for name, spec in DROPDOWNS.items()}
    for name, (other, cached) in DROPDOWNS.items():
        paragraph, after = Document(BytesIO(dropdowns[name])).paragraphs
        assert after.text == "After"
        control, = paragraph._p.xpath("./w:sdt")
        choices, = control.findall(f"{qn('w:sdtPr')}/{qn('w:dropDownList')}")
        assert choices.get(qn("w:lastValue")) == "selected"
        assert [(item.get(qn("w:displayText")), item.get(qn("w:value"))) for item in choices] == [
            ("Alpha Delta", "selected"), (other, "other")
        ]
        assert control.find(f"{qn('w:sdtContent')}/{qn('w:r')}/{qn('w:t')}").text == cached
    original, alternate, stale = dropdowns.values()
    verify_pair(original, alternate, b'w:displayText="Other"', b'w:displayText="Unused"')
    verify_pair(original, stale, b"<w:t>Alpha Delta</w:t>", b"<w:t>Stale cache</w:t>")
    fixtures.update(dropdowns)
    for name, bold in ((LOCKED, False), (BOLD, True)):
        data = generate("template-control", cached="Afi", locked=True, bold=bold)
        paragraph, after = Document(BytesIO(data)).paragraphs
        assert paragraph.text == "See  now" and after.text == "After"
        lock, = paragraph._p.xpath("./w:sdt/w:sdtPr/w:lock")
        assert lock.get(qn("w:val")) == "sdtLocked"
        text, = paragraph._p.xpath("./w:sdt/w:sdtContent/w:r/w:t")
        assert text.text == "Afi"
        bold_nodes = paragraph._p.xpath("./w:sdt/w:sdtContent/w:r/w:rPr/w:b")
        assert [node.get(qn("w:val")) for node in bold_nodes] == (["1"] if bold else [])
        fixtures[name] = data
    verify_pair(
        fixtures[LOCKED], fixtures[BOLD], b"<w:r><w:t>Afi</w:t>",
        b'<w:r><w:rPr><w:b w:val="1"/></w:rPr><w:t>Afi</w:t>',
    )
    return fixtures


def verify_neighbor_edit(editor, source, neighbor_index, before_text, scratch):
    """Edit through the core, not through layout (which rejects the bold input)."""
    def request(command, **fields):
        result = subprocess.run(
            [editor],
            input=json.dumps(dict(command=command, source=str(source), **fields)),
            capture_output=True,
            text=True,
            check=True,
        )
        return json.loads(result.stdout)["result"]

    inspected = request("inspect")
    paragraph = inspected["body"][neighbor_index]
    assert paragraph["text"] == before_text
    output = scratch / f"{source.stem}-edited.docx"
    request(
        "save-copy", snapshot=inspected["snapshot"], output=str(output),
        edits=[dict(kind="text-insertion", target=paragraph["target"], position=2, text="!")],
    )
    assert Document(output).paragraphs[neighbor_index].text == before_text[:2] + "!" + before_text[2:]
    with ZipFile(source) as before, ZipFile(output) as after:
        main = "word/document.xml"
        assert before.namelist() == after.namelist()
        assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {main}

        def controls(package):
            return re.findall(rb"<w:sdt>.*?</w:sdt>", package.read(main), re.S)

        original = controls(before)
        assert len(original) == 1 and b'w:val="template-control"' in original[0]
        assert controls(after) == original


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    parser.add_argument("--editor", type=Path, help="optional native rocx binary for neighbor-edit checks")
    parser.add_argument("--template", type=Path, help="also check the real Rust catalog template")
    args = parser.parse_args()
    if args.template and args.editor is None:
        parser.error("--template requires --editor")
    for name, data in verify().items():
        fixture = Path(__file__).with_name(name)
        if args.generate:
            fixture.write_bytes(data)
        elif fixture.read_bytes() != data:
            parser.exit(1, f"{name} differs from independent regeneration\n")
    if args.editor:
        with TemporaryDirectory(prefix="rocx-control-edit-") as tmp:
            scratch = Path(tmp)
            for name in (LOCKED, BOLD):
                verify_neighbor_edit(
                    args.editor.resolve(), Path(__file__).with_name(name), 1, "After", scratch,
                )
            if args.template:
                verify_neighbor_edit(
                    args.editor.resolve(), args.template, 1,
                    "Template retained paragraph: insertion appears before this.", scratch,
                )
    print("Fixtures OK: text and drop-down controls, including locked regular/bold cache pair")
