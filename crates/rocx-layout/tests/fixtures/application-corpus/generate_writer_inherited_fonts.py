"""Derive font-slot, alignment and inline page-break probes from Writer's export."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from lxml import etree

FIXTURES = Path(__file__).resolve().parent
W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"


def w(name):
    return f"{{{W}}}{name}"


def derivative(*, keep_slots, keep_logical_start=False, keep_inline_break=False):
    out = BytesIO()
    with (
        ZipFile(FIXTURES / "writer-single-column.docx") as original,
        ZipFile(out, "w") as derived,
    ):
        for entry in original.infolist():
            data = original.read(entry)
            if entry.filename == "word/document.xml" and not keep_inline_break:
                root = etree.fromstring(data)
                body = root.find(w("body"))
                first, second, _ = body.findall(w("p"))
                run = first[-1]
                assert run.tag == w("r") and run[0].get(w("type")) == "page"
                first.remove(run)
                # The comparison control uses a direct break-before.
                props = second.find(w("pPr"))
                assert props[0].tag == w("pStyle")
                props.insert(1, etree.Element(w("pageBreakBefore")))
                if not keep_logical_start:
                    for alignment in body.iter(w("jc")):
                        assert alignment.get(w("val")) == "start"
                        alignment.set(w("val"), "left")
            elif entry.filename == "word/styles.xml":
                root = etree.fromstring(data)
                defaults = root.find(f"{w('docDefaults')}/{w('rPrDefault')}/{w('rPr')}")
                normal = next(
                    s for s in root.findall(w("style")) if s.get(w("styleId")) == "Normal"
                )
                normal.remove(normal.find(w("pPr")))
                # Both active layers keep Writer's literal face declarations
                # and sizes. Other inherited formatting is not in this probe.
                for props in (defaults, normal.find(w("rPr"))):
                    for prop in list(props):
                        if prop.tag not in {w("rFonts"), w("sz")}:
                            props.remove(prop)
                    if not keep_slots:
                        fonts = props.find(w("rFonts"))
                        for attr in ("eastAsia", "cs"):
                            del fonts.attrib[w(attr)]
            else:
                derived.writestr(entry, data)
                continue
            derived.writestr(entry, etree.tostring(root, encoding="UTF-8", xml_declaration=True))
    result = out.getvalue()
    doc = Document(BytesIO(result))
    assert [p.text for p in doc.paragraphs] == [
        "The orchard gate opens at dawn.",
        "The next sheet starts here.",
        "Editable orchard sentinel.",
    ]
    assert doc.paragraphs[1].paragraph_format.page_break_before is (
        None if keep_inline_break else True
    )
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    for suffix in ("", "-latin-only", "-logical-start", "-inline-break"):
        path = FIXTURES / f"writer-inherited-fonts{suffix}.docx"
        data = derivative(
            keep_slots=suffix != "-latin-only",
            keep_logical_start=suffix == "-logical-start",
            keep_inline_break=suffix == "-inline-break",
        )
        if args.check:
            assert path.read_bytes() == data, f"{path.name} is out of date"
        else:
            path.write_bytes(data)


if __name__ == "__main__":
    main()
