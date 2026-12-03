"""Build independent DOCX controls and measure their exported PDF word boxes."""

import argparse
import hashlib
from itertools import groupby
import json
import os
from pathlib import Path
import subprocess
import tempfile
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.enum.section import WD_SECTION_START
from docx.enum.text import WD_BREAK
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Inches, Pt
from docx.text.paragraph import Paragraph


ENV = {**os.environ, "LC_ALL": "C.UTF-8", "TZ": "UTC"}
WRITER = "LibreOffice 25.8.7.3 580(Build:3)"
FONT_SHA = "ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280"
MAIN = "word/document.xml"
WORDS = ("Orchard", "Brook", "Maple", "Aspen", "Cedar", "Willow", "Birch")
ROW_VARIANTS = ("grid-off", "lines-360", "lines-480", "lines-180", "lines-explicit",
                "lines-par-off", "lines-run-off", "lines-no-char-delta", "spacing-exact",
                "lines-spacing-exact")
SECTION_VARIANTS = ("section-next-page", "section-next-column", "section-continuous",
                    "section-next-column-no-grid")
COLUMN_CONTROL = "inline-column-break"
SOFT_WORDS = (*WORDS, "Hawthorn", "Hickory", "Laurel", "Linden", "Spruce",
              "Sycamore", "Tamarack", "Hemlock", "Chestnut", "Redwood", "Alder")
SOFT_VARIANTS = {
    f"soft-{size}-{label}": (size, mode, pitch)
    for size in (12, 18)
    for label, mode, pitch in (("off", "default", 360), ("lines", "lines", 360),
                               ("lines-half", "lines", 180))
}
CATALOG_SUFFIXES = (".docx", ".edited.docx", ".run-text.docx", ".entry-text.docx",
                    ".entry-edits.docx", ".objects.docx", ".controls.docx")


def prop(parent, tag, *, before=None, **attrs):
    child = parent.find(qn(f"w:{tag}"))
    if child is None:
        child = OxmlElement(f"w:{tag}")
        if before is None:
            parent.append(child)
        else:
            parent.insert_element_before(child, f"w:{before}")
    for key, value in attrs.items():
        child.set(qn(f"w:{key}"), str(value))
    return child


def grid(section, mode, pitch=360, char_delta=-4096):
    prop(section, "docGrid", type=mode, linePitch=pitch, charSpace=char_delta)


def document():
    doc = Document()
    prop(doc.settings.element, "zoom", percent=100)
    section = doc.sections[0]
    section.page_width = Inches(6)
    section.page_height = Inches(4)
    section.top_margin = section.bottom_margin = Inches(1)
    section.left_margin = section.right_margin = Inches(1)
    normal = doc.styles["Normal"]
    normal.font.name = "DejaVu Sans"
    normal.font.size = Pt(12)
    # Pin all script slots without inherited theme substitutions.
    prop(normal.element.rPr, "rFonts", ascii="DejaVu Sans", hAnsi="DejaVu Sans",
         eastAsia="DejaVu Sans", cs="DejaVu Sans")
    lang = doc.styles.element.find(".//" + qn("w:lang"))
    lang.set(qn("w:eastAsia"), "ja-JP")
    return doc


def rows(doc, words, *, separator="\n"):
    p = doc.add_paragraph()
    f = p.paragraph_format
    f.space_before = f.space_after = Pt(0)
    f.line_spacing = 1.0
    f.widow_control = f.keep_with_next = f.keep_together = False
    r = p.add_run(separator.join(words))
    return p, r


def read_parts(path):
    with ZipFile(path) as archive:
        return {entry: archive.read(entry) for entry in archive.namelist()}


def check_variants(out, names, undo):
    """Check derivatives only change document.xml and only at the assigned nodes."""
    original = read_parts(out / f"{names[0]}.docx")
    for name in names[1:]:
        parts = read_parts(out / f"{name}.docx")
        assert parts.keys() == original.keys(), name
        assert {part for part in parts if parts[part] != original[part]} == {MAIN}, name
        doc = Document(out / f"{name}.docx")
        undo(name, doc)
        assert ET.canonicalize(doc.element.xml) == ET.canonicalize(
            Document(out / f"{names[0]}.docx").element.xml), name


def build(out):
    for name in ROW_VARIANTS:
        doc = document()
        p, r = rows(doc, WORDS)
        mode = "default" if name in ("grid-off", "spacing-exact") else "lines"
        pitch = {"lines-480": 480, "lines-180": 180}.get(name, 360)
        grid(doc.sections[0]._sectPr, mode, pitch, 0 if name == "lines-no-char-delta" else -4096)
        if name in ("lines-explicit", "lines-par-off", "lines-run-off"):
            prop(p._p.pPr, "snapToGrid", before="spacing", val=int(name != "lines-par-off"))
        if name == "lines-run-off":
            prop(r._r.get_or_add_rPr(), "snapToGrid", val=0)
        if name in ("spacing-exact", "lines-spacing-exact"):
            p.paragraph_format.line_spacing = Pt(36)
        path = out / f"{name}.docx"
        doc.save(path)
        assert Document(path).paragraphs[0].text == "\n".join(WORDS)

    def undo_rows(name, doc):
        grid(doc.sections[0]._sectPr, "default")
        p = doc.paragraphs[0]
        if name in ("lines-explicit", "lines-par-off", "lines-run-off"):
            p._p.pPr.remove(p._p.pPr.find(qn("w:snapToGrid")))
        if name == "lines-run-off":
            p.runs[0]._r.remove(p.runs[0]._r.rPr)
        if name in ("spacing-exact", "lines-spacing-exact"):
            p.paragraph_format.line_spacing = 1.0

    check_variants(out, ROW_VARIANTS, undo_rows)
    check_variants(out, ("spacing-exact", "lines-spacing-exact"),
                   lambda _, doc: grid(doc.sections[0]._sectPr, "default"))

    for name in SECTION_VARIANTS:
        doc = document()
        first = doc.sections[0]._sectPr
        prop(first, "cols", num=2, space=360, sep=1)
        grid(first, "default")
        rows(doc, ("Before",))
        kind = {
            "section-next-page": WD_SECTION_START.NEW_PAGE,
            "section-continuous": WD_SECTION_START.CONTINUOUS,
        }.get(name, WD_SECTION_START.NEW_COLUMN)
        section = doc.add_section()
        # Make even the default NextPage value explicitly authored.
        prop(section._sectPr, "type", before="pgSz", val=kind.xml_value)
        grid(section._sectPr, "default" if name.endswith("no-grid") else "lines")
        p, r = rows(doc, WORDS[:3])
        prop(p._p.pPr, "snapToGrid", before="spacing", val=1)
        prop(r._r.get_or_add_rPr(), "snapToGrid", val=0)
        path = out / f"{name}.docx"
        doc.save(path)
        opened = Document(path)
        assert opened.paragraphs[0].text == "Before" and opened.paragraphs[-1].text == "\n".join(WORDS[:3])
        assert opened.sections[1].start_type == kind

    def undo_section(name, doc):
        if name != "section-next-page":
            prop(doc.sections[1]._sectPr, "type", val="nextPage")
        if name == "section-next-column-no-grid":
            grid(doc.sections[1]._sectPr, "lines")

    check_variants(out, SECTION_VARIANTS, undo_section)
    check_variants(out, ("section-next-column", "section-next-column-no-grid"),
                   lambda _, doc: grid(doc.sections[1]._sectPr, "lines"))

    doc = document()
    first = doc.sections[0]._sectPr
    prop(first, "cols", num=2, space=360, sep=1)
    grid(first, "default")
    _, first_run = rows(doc, ("Before",))
    first_run.add_break(WD_BREAK.COLUMN)
    rows(doc, WORDS[:3])
    doc.save(out / f"{COLUMN_CONTROL}.docx")

    for name, (size, mode, pitch) in SOFT_VARIANTS.items():
        doc = document()
        doc.sections[0].page_width = Inches(4)
        grid(doc.sections[0]._sectPr, mode, pitch)
        _, run = rows(doc, SOFT_WORDS, separator=" ")
        if size != 12:
            run.font.size = Pt(size)
        path = out / f"{name}.docx"
        doc.save(path)
        p, = Document(path).paragraphs
        assert p.text == " ".join(SOFT_WORDS), name
        run, = p.runs
        assert len(run._r.findall(qn("w:t"))) == 1 and run._r.find(qn("w:br")) is None, name
        assert run.font.size == (Pt(size) if size != 12 else None)

    def undo_soft(name, doc):
        grid(doc.sections[0]._sectPr, "default")
        if SOFT_VARIANTS[name][0] != 12:
            r = doc.paragraphs[0].runs[0]._r
            r.remove(r.rPr)

    check_variants(out, tuple(SOFT_VARIANTS), undo_soft)


def pdf_words(pdf, words):
    tree = ET.fromstring(subprocess.check_output(["pdftotext", "-bbox", pdf, "-"], env=ENV))
    pages = tree.findall(".//{*}page")
    positions = {}
    for page, node in enumerate(pages, 1):
        for word in node.findall("{*}word"):
            if word.text in words:
                assert word.text not in positions, (pdf, word.text)
                positions[word.text] = (page, *(round(float(word.get(edge)), 3)
                                              for edge in ("xMin", "yMin", "xMax", "yMax")))
    assert positions.keys() == set(words), (pdf, positions)
    return {"pages": len(pages), "boxes": {word: positions[word] for word in words}}


def measure(pdf_dir, *, allow_original_set=False):
    controls = {name: WORDS for name in ROW_VARIANTS}
    controls.update({name: ("Before", *WORDS[:3]) for name in (*SECTION_VARIANTS, COLUMN_CONTROL)})
    if not allow_original_set or any((pdf_dir / f"{name}.pdf").is_file() for name in SOFT_VARIANTS):
        controls.update({name: SOFT_WORDS for name in SOFT_VARIANTS})
    return {name: pdf_words(pdf_dir / f"{name}.pdf", words) for name, words in controls.items()}


def check_writer(result):
    def row(name, word):
        return result[name]["boxes"][word]

    def advance(name):
        return round(row(name, "Brook")[2] - row(name, "Orchard")[2], 3)

    assert result["grid-off"] == result["lines-par-off"]
    assert result["lines-360"] == result["lines-explicit"] == result["lines-run-off"]
    assert result["lines-360"] == result["lines-no-char-delta"] == result["lines-180"]
    assert [advance(name) for name in ("grid-off", "lines-360", "lines-480", "spacing-exact")] == [
        14, 18, 24, 36]
    for word in WORDS:
        off, on = row("grid-off", word), row("lines-360", word)
        assert (off[0], off[1], off[3]) == (on[0], on[1], on[3])
    assert row("lines-360", "Orchard")[2] > row("grid-off", "Orchard")[2]
    assert row("lines-480", "Willow")[0] == 1 and row("lines-480", "Birch")[0] == 2
    assert advance("lines-spacing-exact") == advance("spacing-exact") == 36
    assert row("lines-spacing-exact", "Orchard")[2] < row("spacing-exact", "Orchard")[2]
    assert result["section-next-column"] == result["section-next-column-no-grid"]
    for name, page, step in (("section-next-page", 2, 18), ("section-next-column", 2, 14),
                             ("section-continuous", 1, 14), (COLUMN_CONTROL, 1, 14)):
        assert row(name, "Before")[0] == 1 and row(name, "Orchard")[0] == page
        assert advance(name) == step
    assert row(COLUMN_CONTROL, "Orchard")[1] > row(COLUMN_CONTROL, "Before")[1] + 100
    assert row("section-next-column", "Orchard")[1] == row("section-next-column", "Before")[1]

    # All line boundaries in these samples are ordinary soft wraps.
    def wrapped(name):
        boxes = result[name]["boxes"]
        key = lambda word: (boxes[word][0], boxes[word][2])
        return [(page, top, tuple(words)) for (page, top), words in groupby(SOFT_WORDS, key)]

    for size, step, first, page_counts, row_counts in (
        (12, (14, 18, 18), (72.014, 74.014, 74.014), (1, 1, 1), ((7,), (7,), (7,))),
        (18, (20.95, 36, 27), (71.996, 79.496, 74.996), (2, 3, 3), ((6, 5), (4, 4, 3), (5, 5, 1))),
    ):
        names = tuple(f"soft-{size}-{label}" for label in ("off", "lines", "lines-half"))
        assert tuple(result[name]["pages"] for name in names) == page_counts
        regular = wrapped(names[0])
        for name, pitch, top, counts in zip(names, step, first, row_counts, strict=True):
            rows = wrapped(name)
            assert [words for _, _, words in rows] == [words for _, _, words in regular], name
            assert tuple(sum(row[0] == page for row in rows) for page in range(1, len(counts) + 1)) == counts
            for _, sheet_rows in groupby(rows, key=lambda row: row[0]):
                positions = [y for _, y, _ in sheet_rows]
                assert positions[0] == top, name
                assert all(round(b - a, 3) == pitch for a, b in zip(positions, positions[1:])), name
            for word in SOFT_WORDS:
                a, b = row(names[0], word), row(name, word)
                assert (a[1], a[3]) == (b[1], b[3]), (name, word)


def catalog_inputs(stem):
    """Verify the authored context independently from the layout importer."""
    def tag(name):
        return qn(f"w:{name}")

    inventory = {}
    for suffix in CATALOG_SUFFIXES:
        path = Path(f"{stem}{suffix}")
        doc = Document(path)
        section = doc.sections[2]
        assert section.start_type == WD_SECTION_START.NEW_COLUMN, path
        section_xml = section._sectPr
        for element, values in (
            ("docGrid", {"type": "lines", "linePitch": "360", "charSpace": "-4096"}),
            ("cols", {"num": "2", "space": "360", "sep": "1"}),
            ("lnNumType", {"countBy": "5", "start": "0", "distance": "240", "restart": "newSection"}),
            ("vAlign", {"val": "center"}),
        ):
            child = section_xml.find(tag(element))
            assert child is not None, (path, element)
            assert {tag(key): value for key, value in values.items()} == child.attrib, (path, child.attrib)
        paragraphs = [block for block in section.iter_inner_content()
                      if isinstance(block, Paragraph)]
        assert paragraphs[0].text.startswith("09 Section: break=nextColumn;")
        p, = (p for p in paragraphs if p.text.startswith("Grid snapping:"))
        assert p._p.pPr.find(tag("snapToGrid")).get(tag("val")) == "1"
        r, = p.runs
        assert r._r.rPr.find(tag("snapToGrid")).get(tag("val")) == "0"
        inventory[suffix] = hashlib.sha256(path.read_bytes()).hexdigest()
    return inventory


def writer_pdf(out, paths):
    pdf_dir = out / "pdf"
    pdf_dir.mkdir()
    subprocess.run(["soffice", f"-env:UserInstallation={(out / 'profile').as_uri()}",
                    "--headless", "--convert-to", "pdf:writer_pdf_Export",
                    "--outdir", pdf_dir, *paths], check=True, env=ENV,
                   stdout=subprocess.DEVNULL)
    return pdf_dir


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--generate", type=Path, help="write DOCX controls for another reference (new directory)")
    mode.add_argument("--measure", type=Path, help="measure existing PDF exports with matching basenames")
    mode.add_argument("--catalog-stem", type=Path, help="verify seven authored packages (basename without .docx)")
    args = parser.parse_args()
    if args.catalog_stem:
        print(json.dumps(catalog_inputs(args.catalog_stem), indent=2))
        return
    if args.generate:
        args.generate.mkdir()
        build(args.generate)
        return
    if args.measure:
        print(json.dumps(measure(args.measure, allow_original_set=True), indent=2))
        return

    assert subprocess.check_output(["soffice", "--version"], env=ENV, text=True).strip() == WRITER
    font = Path(subprocess.check_output(["fc-match", "-f", "%{file}", "DejaVu Sans"],
                                        env=ENV, text=True))
    assert hashlib.sha256(font.read_bytes()).hexdigest() == FONT_SHA, font
    preferred = Path("/tmp/opencode")
    with tempfile.TemporaryDirectory(prefix="rocx-lines-grid.", dir=preferred if preferred.is_dir() else None) as tmp:
        out = Path(tmp)
        build(out)
        paths = [out / f"{name}.docx" for name in
                 (*ROW_VARIANTS, *SECTION_VARIANTS, COLUMN_CONTROL, *SOFT_VARIANTS)]
        result = measure(writer_pdf(out, paths))
        check_writer(result)
        print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
