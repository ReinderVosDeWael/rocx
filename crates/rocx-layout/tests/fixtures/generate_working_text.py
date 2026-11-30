"""Generate or independently verify the #98 working-text fixture."""

import argparse
from datetime import datetime, timezone
from fractions import Fraction
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.shared import Twips

FIXTURE = Path(__file__).with_name("working-text.docx")
MAIN = "word/document.xml"
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
METRICS = {
    "page_width": 1301,
    "page_height": 1440,
    "left_margin": 201,
    "right_margin": 199,
    "top_margin": 200,
    "bottom_margin": 200,
}
LAYOUT_UNITS = (4163, 4608, 643, 637, 640, 640)
SOURCE = ("Ae\u0301😀B", "Keep", "", "two runs", "one\ntwo")
EDITS = (
    (4, 4, " small words", "Ae\u0301😀 small wordsB"),
    (1, 3, "o\u0301", "Ao\u0301😀 small wordsB"),
    (16, 17, "", "Ao\u0301😀 small words"),
)


def generate():
    doc = Document()
    doc.core_properties.title = "Working text fixture (#98)"
    stamp = datetime(2000, 1, 1, tzinfo=timezone.utc)
    doc.core_properties.created = doc.core_properties.modified = stamp
    section = doc.sections[0]
    for name, twips in METRICS.items():
        setattr(section, name, Twips(twips))

    for text in SOURCE[:3]:
        doc.add_paragraph(text)
    paragraph = doc.add_paragraph()
    paragraph.add_run("two ")
    paragraph.add_run("runs")
    doc.add_paragraph(SOURCE[4])

    raw = BytesIO()
    doc.save(raw)
    result = BytesIO()
    with ZipFile(raw) as source, ZipFile(result, "w") as target:
        for name in sorted(source.namelist()):
            # Explicit stable entry order, timestamp, platform, and permissions.
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            target.writestr(entry, source.read(name), ZIP_DEFLATED, compresslevel=9)
    return result.getvalue()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def verify_readback(data, texts):
    doc = Document(BytesIO(data))
    require(tuple(p.text for p in doc.paragraphs) == texts, "unexpected paragraph text")
    require(len(doc.sections) == 1, "expected one section")
    section = doc.sections[0]
    twips = tuple(getattr(section, name).twips for name in METRICS)
    require(twips == tuple(METRICS.values()), f"unexpected page dimensions/margins: {twips!r}")
    units = tuple(round(Fraction(value * 64, 20)) for value in twips)
    require(units == LAYOUT_UNITS, f"unexpected page layout units: {units!r}")


def body_from_xml(payload):
    parser = ET.XMLParser(target=ET.TreeBuilder(insert_comments=True, insert_pis=True))
    body = ET.fromstring(payload, parser=parser).find(f"{W}body")
    require(body is not None, "missing main document body")
    require(
        [child.tag for child in body] == [f"{W}p"] * len(SOURCE) + [f"{W}sectPr"],
        "unexpected main document body structure",
    )
    return body


def verify_source(data):
    verify_readback(data, SOURCE)
    with ZipFile(BytesIO(data)) as package:
        body = body_from_xml(package.read(MAIN))
    text_run = (f"{W}t",)
    expected = (
        (text_run,),
        (text_run,),
        (),
        (text_run, text_run),
        ((f"{W}t", f"{W}br", f"{W}t"),),
    )
    for index, (paragraph, run_shapes) in enumerate(zip(body, expected)):
        require(
            [node.tag for node in paragraph] == [f"{W}r"] * len(run_shapes)
            and tuple(tuple(child.tag for child in run) for run in paragraph) == run_shapes,
            f"unexpected run structure in source paragraph {index}",
        )
    text = SOURCE[0]
    for start, end, replacement, expected_text in EDITS:
        require(0 <= start <= end <= len(text), "invalid documented scalar range")
        text = text[:start] + replacement + text[end:]
        require(text == expected_text, "unexpected result for documented scalar range")


def verify_export(source, exported):
    verify_readback(exported, (EDITS[-1][3], *SOURCE[1:]))
    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(exported)) as after:
        names = set(before.namelist())
        require(
            names == set(after.namelist())
            and len(names) == len(before.namelist()) == len(after.namelist()),
            "changed or duplicate package entry names",
        )
        for name in sorted(names - {MAIN}):
            require(before.read(name) == after.read(name), f"changed payload: {name}")
        original_body = body_from_xml(before.read(MAIN))
        exported_body = body_from_xml(after.read(MAIN))
    del original_body[0], exported_body[0]
    require(
        ET.canonicalize(ET.tostring(original_body), with_comments=True)
        == ET.canonicalize(ET.tostring(exported_body), with_comments=True),
        "changed body content outside paragraph 0",
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--generate", action="store_true", help="regenerate working-text.docx")
    mode.add_argument("--export", type=Path, help="also check a saved DOCX after all three edits")
    args = parser.parse_args()
    source = generate() if args.generate else FIXTURE.read_bytes()
    verify_source(source)
    if args.generate:
        FIXTURE.write_bytes(source)
    print(f"Source OK: paragraphs={SOURCE!r}, page metrics (1/64 pt)={LAYOUT_UNITS}")
    if args.export is not None:
        verify_export(source, args.export.read_bytes())
        print("Export OK: final text, page metrics, other body XML, and all non-main payloads")


if __name__ == "__main__":
    main()
