"""Independent python-docx witnesses for the pinned locked-control profile."""

import argparse
from io import BytesIO
from pathlib import Path
import re
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_keep_next import base_document, deterministic_docx

DIR = Path(__file__).resolve().parent
MAIN = "word/document.xml"
CASES = {"regular": (None, 1459), "bold": ("1", 1459), "off": ("off", 1459),
          "narrow": ("1", 1458), "terminal": ("1", 1459, False)}


def node(tag, **attributes):
    element = OxmlElement(f"w:{tag}")
    for key, value in attributes.items():
        element.set(qn(f"w:{key}"), value)
    return element


def generate(weight, width, suffix=True):
    doc = base_document("Pinned locked control (#54)")
    doc.sections[0].page_width = Twips(width + 400)
    doc.sections[0].page_height = Twips(959)
    defaults, run_default, props = (node(tag) for tag in ("docDefaults", "rPrDefault", "rPr"))
    props.append(node("rFonts", ascii="DejaVu Sans", hAnsi="DejaVu Sans"))
    run_default.append(props)
    defaults.append(run_default)
    doc.styles.element.insert(0, defaults)
    p = doc.add_paragraph("See ")
    control = node("sdt")
    properties = node("sdtPr")
    properties.extend([node("alias", val="Stored text"), node("tag", val="locked"),
                       node("id", val="9"), node("lock", val="sdtLocked"), node("text")])
    payload = node("sdtContent")
    run = p.add_run("Afi")
    if weight is not None:
        run._r.get_or_add_rPr().append(node("b", val=weight))
    payload.append(run._r)
    control.extend([properties, payload])
    p._p.append(control)
    if suffix:
        p.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def control(xml):
    return re.search(rb"<w:sdt>.*?</w:sdt>", xml, re.S).group()


def compare(original, changed):
    with ZipFile(BytesIO(original)) as a, ZipFile(BytesIO(changed)) as b:
        assert a.namelist() == b.namelist()
        assert [n for n in a.namelist() if a.read(n) != b.read(n)] == [MAIN]
        return a.read(MAIN), b.read(MAIN)


def verify_preview(original, preview):
    a, b = compare(original, preview)
    assert control(a) == control(b)
    # The editor can normalize the declaration and root namespace bindings.
    # The actual body bytes must differ only at the neighboring text.
    body = lambda xml: re.search(rb"<w:body>.*?</w:body>", xml, re.S).group()
    assert body(b).replace(b"Af!ter", b"After") == body(a)
    assert [p.text for p in Document(BytesIO(preview)).paragraphs] == ["See  now", "Af!ter"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    parser.add_argument("--preview", type=Path)
    args = parser.parse_args()
    samples = {name: generate(*case) for name, case in CASES.items()}
    for name, data in samples.items():
        path = DIR / f"physical-locked-weight-{name}.docx"
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data
        doc = Document(BytesIO(data))
        assert [p.text for p in doc.paragraphs] == ["See " if name == "terminal" else "See  now", "After"]
        assert doc.element.xpath("//w:sdtContent/w:r/w:t")[0].text == "Afi"
    for name in ("bold", "off"):
        a, b = compare(samples["regular"], samples[name])
        prop = f'<w:rPr><w:b w:val="{CASES[name][0]}"/></w:rPr>'.encode()
        assert b.count(prop) == 1 and b.replace(prop, b"") == a
    a, b = compare(samples["bold"], samples["narrow"])
    assert b.replace(b'w:w="1858"', b'w:w="1859"') == a
    a, b = compare(samples["bold"], samples["terminal"])
    suffix = b'<w:r><w:t xml:space="preserve"> now</w:t></w:r>'
    assert a.count(suffix) == 1 and a.replace(suffix, b"") == b
    if args.preview:
        verify_preview(samples["bold"], args.preview.read_bytes())
    print("Locked-control inputs are reproducible; verified requested preview preservation.")


if __name__ == "__main__":
    main()
