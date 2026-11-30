"""Generate and independently verify the #99 font-size fixture."""

import argparse
from datetime import datetime, timezone
from fractions import Fraction
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from docx.enum.style import WD_STYLE_TYPE
from docx.oxml.ns import qn
from docx.shared import Pt, Twips

FIXTURE = Path(__file__).with_name("physical-font-sizes.docx")
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
PAGE_TWIPS = {
    "page_width": 1441,
    "page_height": 1680,
    "left_margin": 200,
    "right_margin": 179,
    "top_margin": 201,
    "bottom_margin": 199,
}


def generate():
    doc = Document()
    doc.core_properties.title = "Physical font sizes fixture (#99)"
    stamp = datetime(2000, 1, 1, tzinfo=timezone.utc)
    doc.core_properties.created = doc.core_properties.modified = stamp
    for name, value in PAGE_TWIPS.items():
        setattr(doc.sections[0], name, Twips(value))

    # The size-only profile refuses unrelated theme fonts, language, complex
    # script size and automatic line spacing in the stock template defaults.
    defaults = doc.styles.element.find(qn("w:docDefaults"))
    for child in list(defaults):
        if child.tag != qn("w:rPrDefault"):
            defaults.remove(child)
    run_defaults = defaults.find(qn("w:rPrDefault")).find(qn("w:rPr"))
    for child in list(run_defaults):
        if child.tag != qn("w:sz"):
            run_defaults.remove(child)

    base = doc.styles.add_style("FixtureSizeBase", WD_STYLE_TYPE.PARAGRAPH)
    base.font.size = Pt(10.5)
    derived = doc.styles.add_style("FixtureSizeDerived", WD_STYLE_TYPE.PARAGRAPH)
    derived.base_style = base

    mixed = doc.add_paragraph(style=derived)
    mixed.add_run("small ")
    mixed.add_run("e\u0301😀").font.size = Pt(19.5)
    mixed.add_run(" tail")

    split = doc.add_paragraph(style=base)
    split.add_run("of")
    split.add_run("fice")
    doc.add_paragraph("One plain run", style=derived)

    raw = BytesIO()
    doc.save(raw)
    result = BytesIO()
    with ZipFile(raw) as source, ZipFile(result, "w") as target:
        for name in sorted(source.namelist()):
            # Fix ZIP order and metadata rather than inheriting save-time values.
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            target.writestr(entry, source.read(name), ZIP_DEFLATED, compresslevel=9)
    return result.getvalue()


def check(actual, expected, label):
    if actual != expected:
        raise ValueError(f"{label}: expected {expected!r}, got {actual!r}")


def verify(data):
    doc = Document(BytesIO(data))
    check(len(doc.sections), 1, "section count")
    section = doc.sections[0]
    twips = tuple(getattr(section, name).twips for name in PAGE_TWIPS)
    check(twips, tuple(PAGE_TWIPS.values()), "page metrics (twips)")
    check(
        tuple(round(Fraction(value * 64, 20)) for value in twips),
        (4611, 5376, 640, 573, 643, 637),
        "page metrics (1/64 pt)",
    )
    check(
        tuple(p.text for p in doc.paragraphs),
        ("small e\u0301😀 tail", "office", "One plain run"),
        "paragraph text",
    )
    check(
        tuple(tuple(r.text for r in p.runs) for p in doc.paragraphs),
        (("small ", "e\u0301😀", " tail"), ("of", "fice"), ("One plain run",)),
        "run text",
    )

    with ZipFile(BytesIO(data)) as package:
        body = ET.fromstring(package.read("word/document.xml")).find(f"{W}body")
        styles = ET.fromstring(package.read("word/styles.xml"))
    check([child.tag for child in body], [f"{W}p"] * 3 + [f"{W}sectPr"], "body shape")
    sect_pr = body[-1]
    check(
        [child.tag for child in sect_pr],
        [f"{W}{name}" for name in ("pgSz", "pgMar", "cols", "docGrid")],
        "section shape (no bidi, header/footer references, or nested sections)",
    )
    cols = sect_pr.find(f"{W}cols")
    check((cols.get(f"{W}num", "1"), len(cols)), ("1", 0), "section columns")
    defaults = styles.find(f"{W}docDefaults")
    check([child.tag for child in defaults], [f"{W}rPrDefault"], "default property groups")
    default_run = defaults.find(f"{W}rPrDefault").find(f"{W}rPr")
    check([child.tag for child in default_run], [f"{W}sz"], "default run properties")

    base = styles.find(f"{W}style[@{W}styleId='FixtureSizeBase']")
    derived = styles.find(f"{W}style[@{W}styleId='FixtureSizeDerived']")
    check(base.get(f"{W}type"), "paragraph", "base style type")
    check(derived.get(f"{W}type"), "paragraph", "derived style type")
    check([child.tag for child in base], [f"{W}name", f"{W}rPr"], "base style shape")
    check([child.tag for child in derived], [f"{W}name", f"{W}basedOn"], "derived style shape")
    check(derived.find(f"{W}basedOn").get(f"{W}val"), "FixtureSizeBase", "derived base")
    base_rpr = base.find(f"{W}rPr")
    check([child.tag for child in base_rpr], [f"{W}sz"], "base run properties")
    base_size = int(base_rpr[0].get(f"{W}val"))
    check(base_size, 21, "base size (half-points)")

    expected = (
        ("FixtureSizeDerived", (None, 39, None), ((0, 6, 21), (6, 9, 39), (9, 14, 21))),
        ("FixtureSizeBase", (None, None), ((0, 6, 21),)),
        ("FixtureSizeDerived", (None,), ((0, 13, 21),)),
    )
    for index, (p, (style_id, sizes, spans)) in enumerate(zip(body[:-1], expected)):
        check([child.tag for child in p], [f"{W}pPr"] + [f"{W}r"] * len(sizes), f"p{index}")
        check([child.tag for child in p[0]], [f"{W}pStyle"], f"p{index} properties")
        check(p[0][0].get(f"{W}val"), style_id, f"p{index} style")
        effective = []
        start = 0
        for run, direct in zip(p[1:], sizes):
            label = f"p{index} run at scalar {start}"
            shape = [f"{W}t"] if direct is None else [f"{W}rPr", f"{W}t"]
            check([child.tag for child in run], shape, label)
            size = base_size
            if direct is not None:
                check([child.tag for child in run[0]], [f"{W}sz"], f"{label} properties")
                size = int(run[0][0].get(f"{W}val"))
                check(size, direct, f"{label} size (half-points)")
            text = run[-1].text
            if text != text.strip():
                check(
                    run[-1].get("{http://www.w3.org/XML/1998/namespace}space"),
                    "preserve",
                    f"{label} boundary space",
                )
            end = start + len(text)
            if effective and effective[-1][2] == size:
                start = effective.pop()[0]
            effective.append((start, end, size))
            start = end
        check(tuple(effective), spans, f"p{index} effective scalar spans (half-points)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true", help="regenerate physical-font-sizes.docx")
    args = parser.parse_args()
    data = generate() if args.generate else FIXTURE.read_bytes()
    verify(data)
    if data != generate():
        parser.exit(1, "Fixture bytes differ from an independent regeneration\n")
    if args.generate:
        FIXTURE.write_bytes(data)
    print("Fixture OK: page, styles, run structure, effective scalar spans, and reproducible bytes")


if __name__ == "__main__":
    main()
