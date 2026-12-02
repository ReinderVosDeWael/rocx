"""Replay Writer exports and verify corpus admission and an editor-only save copy."""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path
from zipfile import ZipFile

import docx

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[4]
TESTS = HERE.parents[1]
FONT = TESTS / "fonts/DejaVuSans-subset.ttf"
MAIN = "word/document.xml"
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
APP = "{http://schemas.openxmlformats.org/officeDocument/2006/extended-properties}"
WRITER_VERSION = "LibreOffice 25.8.7.3 580(Build:3)"
WRITER_APP = "LibreOffice/25.8.7.3$Linux_X86_64 LibreOffice_project/580$Build-3"
WRITER_TEXT = (
    "The orchard gate opens at dawn.",
    "The next sheet starts here.",
    "Editable orchard sentinel.",
)
EDIT = "Edited orchard sentinel."
WRITER_REJECTION = "styles: unsupported inherited run property w:rFonts"
WRITER = (
    (
        "writer-single-column",
        "c3a7583f6fccbfb172665beec275002e65c4ae687be2e30459a8c18993b4cde7",
        "31b3685b27e1df49161741be2c36225d2e7ba6e0f94c9c133509818f9264f523",
    ),
    (
        "writer-two-columns",
        "057fa5ef026529c1af80b7cb214edae392a0e79b1a1d5163d711788788dd68f7",
        "750625eed975047ab481e816ca07866f9daf98c92fe70de0d3f375dbbefacc8f",
    ),
)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def package(path):
    with ZipFile(path) as archive:
        names = archive.namelist()
        assert len(set(names)) == len(names), path
        return {name: archive.read(name) for name in names}


def readback(path, expected):
    document = docx.Document(path)
    assert len(document.sections) == 1, path
    assert tuple(p.text for p in document.paragraphs) == expected, path
    return document


def probe(binary, path, *args):
    return subprocess.check_output([binary, FONT, path, *args])


def rejection(binary, path, expected):
    assert json.loads(probe(binary, path, "--diagnostic")) == expected, path
    print(f"{path.name}: rejected — {expected}")


def editor_request(binary, **request):
    payload = json.loads(subprocess.check_output([binary], input=json.dumps(request).encode()))
    assert payload["ok"], payload
    return payload["result"]


def check_writer_edit(editor, layout, source, output):
    inspection = editor_request(editor, command="inspect", source=str(source))
    assert inspection["snapshot"] == digest(source)
    target = inspection["body"][2]
    assert target["type"] == "paragraph" and target["text"] == WRITER_TEXT[2]
    [run] = target["runs"]
    result = editor_request(
        editor,
        command="save-copy",
        source=str(source),
        output=str(output),
        snapshot=inspection["snapshot"],
        edits=[{
            "kind": "run-text",
            "target": target["target"],
            "inline_index": run["inline_index"],
            "text": EDIT,
        }],
    )
    assert digest(source) == inspection["snapshot"]
    assert digest(output) == result["output_snapshot"]
    readback(output, (*WRITER_TEXT[:2], EDIT))

    before, after = package(source), package(output)
    assert before.keys() == after.keys()
    assert {name for name in before if before[name] != after[name]} == {MAIN}
    original = ET.fromstring(before[MAIN])
    edited = ET.fromstring(after[MAIN])
    paragraphs = edited.findall(f"./{W}body/{W}p")
    [text] = paragraphs[2].iter(f"{W}t")
    assert text.text == EDIT
    text.text = WRITER_TEXT[2]
    # With this one text value restored, even the page break and section
    # declaration must match (ignoring lexical XML serialization differences).
    assert ET.canonicalize(ET.tostring(original)) == ET.canonicalize(ET.tostring(edited))
    rejection(layout, output, WRITER_REJECTION)
    print(f"{source.name}: ordinary-editor save/readback passed; SHA-256 {digest(output)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--layout", type=Path, default=ROOT / "target/debug/examples/next_page_sections")
    parser.add_argument("--editor", type=Path, default=ROOT / "target/debug/rocx")
    parser.add_argument("--writer", default="libreoffice")
    parser.add_argument("--schema-dir", type=Path, required=True)
    args = parser.parse_args()
    layout, editor = args.layout.resolve(), args.editor.resolve()
    env = {**os.environ, "LC_ALL": "C.UTF-8", "TZ": "UTC"}
    assert subprocess.check_output([args.writer, "--version"], text=True, env=env).strip() == WRITER_VERSION
    assert docx.__version__ == "1.2.0"

    preferred = Path("/tmp/opencode")
    with tempfile.TemporaryDirectory(prefix="rocx-writer.", dir=preferred if preferred.is_dir() else None) as tmp:
        scratch = Path(tmp)
        validated = []
        writer_parts = []
        for name, fodt_sha, docx_sha in WRITER:
            fodt, source = HERE / f"{name}.fodt", HERE / f"{name}.docx"
            assert digest(fodt) == fodt_sha and digest(source) == docx_sha, name
            subprocess.run(
                [args.writer, f"-env:UserInstallation={(scratch / f'profile-{name}').as_uri()}",
                 "--headless", "--convert-to", "docx:Office Open XML Text",
                 "--outdir", scratch, fodt],
                env=env, check=True,
            )
            replay = scratch / source.name
            parts = package(source)
            assert parts == package(replay), name
            assert ET.fromstring(parts["docProps/app.xml"]).findtext(f"{APP}Application") == WRITER_APP
            original = ET.fromstring(parts[MAIN])
            [page_break] = original.iter(f"{W}br")
            assert page_break.attrib == {f"{W}type": "page"}
            first = original.find(f"./{W}body/{W}p")
            assert first[-1][-1] is page_break
            section = original.find(f"./{W}body/{W}sectPr")
            columns = section.find(f"{W}cols")
            if name == "writer-two-columns":
                assert columns.attrib == {
                    f"{W}num": "2", f"{W}equalWidth": "true", f"{W}space": "340", f"{W}sep": "false",
                }
                section.remove(columns)
            else:
                assert columns is None
            writer_parts.append({**parts, MAIN: ET.canonicalize(ET.tostring(original))})
            readback(source, WRITER_TEXT)
            readback(replay, WRITER_TEXT)
            print(f"{name}: {len(parts)} replayed part payloads match")
            rejection(layout, source, WRITER_REJECTION)
            rejection(layout, replay, WRITER_REJECTION)

            output = scratch / f"{name}-edited.docx"
            check_writer_edit(editor, layout, source, output)
            validated.extend([source, output])
        assert writer_parts[0] == writer_parts[1], "Writer pair differs beyond the columns declaration"

        subprocess.run(
            [sys.executable, "-B", ROOT / "tools/validate_ooxml.py", "--schema-dir",
             args.schema_dir, *validated], check=True,
        )

    default = ROOT / "crates/rocx-core/assets/default.docx"
    assert digest(default) == "27601d611318ff4539f29ee969416479693da1be374793ea83f29e730e707ed6"
    readback(default, ())
    rejection(layout, default, "section 0: empty section range is unsupported")
    branded = ROOT / "docs/website/branded_report_template.docx"
    assert digest(branded) == "f02ebc819a2c34aaf440472554e1ac324293d83a4e6b4c9bf266129e8c34a301"
    document = readback(branded, ("{{title}}", "Synthetic quarterly results"))
    assert document.sections[0].header.paragraphs[0].text == "NORTHSTAR  |  SERVICE INSIGHTS"
    rejection(layout, branded, "styles: unsupported inherited run property w:rFonts")

    control = TESTS / "fixtures/physical-two-level-lists.docx"
    assert digest(control) == "8ae0a98ef9e58278689d8a4af403b27358db5ced0621edad8fb6199b02f0ea61"
    readback(control, ("Alpha", "Child", "Plain", "Other", "Branch", "Nested", "Next", "Again"))
    pages = json.loads(probe(layout, control))
    assert len(pages) == 2 and pages[1]["rows"][0][0]["paragraph"] == 7
    assert [[label["text"] for label in page["labels"]] for page in pages] == [
        ["2.", "2.3.", "2.", "2.3.", "2.4.", "3.", "3.3."], [],
    ]
    print(f"{control.name}: supported synthetic control — two sheets")


if __name__ == "__main__":
    main()
