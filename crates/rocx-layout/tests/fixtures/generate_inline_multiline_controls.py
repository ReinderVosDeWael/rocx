"""Independent witnesses for one stored run in an inline multiline control."""

import argparse
from io import BytesIO
from pathlib import Path

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_inline_plain_text_controls import verify_pair
from generate_keep_next import base_document, deterministic_docx


def generate(lock, *, page_break=False):
    doc = base_document("Inline multiline control (#54)")
    doc.sections[0].page_width = Twips(2000)
    doc.sections[0].page_height = Twips(1150)
    paragraph = doc.add_paragraph("See ")
    wrapper = OxmlElement("w:sdt")
    props = OxmlElement("w:sdtPr")
    for name, value in (("tag", "plain-review"), ("id", "9"), ("lock", lock)):
        prop = OxmlElement(f"w:{name}")
        prop.set(qn("w:val"), value)
        props.append(prop)
    multiline = OxmlElement("w:text")
    multiline.set(qn("w:multiLine"), "1")
    props.append(multiline)
    content = OxmlElement("w:sdtContent")
    run = paragraph.add_run("A😀\nDelta")._r
    if page_break:
        run.find(qn("w:br")).set(qn("w:type"), "page")
    content.append(run)
    wrapper.extend((props, content))
    paragraph._p.append(wrapper)
    deletion = OxmlElement("w:del")
    deletion.set(qn("w:id"), "8")
    deletion.set(qn("w:author"), "Casey")
    deleted_run, deleted_text = OxmlElement("w:r"), OxmlElement("w:delText")
    deleted_text.text = "Hidden"
    deleted_run.append(deleted_text)
    deletion.append(deleted_run)
    paragraph._p.append(deletion)
    paragraph.add_run(" now")
    doc.add_paragraph("After")
    return deterministic_docx(doc)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    original = generate("contentLocked")
    alternate = generate("sdtLocked")
    unsupported = generate("contentLocked", page_break=True)
    verify_pair(original, alternate, b'w:val="contentLocked"', b'w:val="sdtLocked"')
    verify_pair(original, unsupported, b"<w:br/>", b'<w:br w:type="page"/>')
    for suffix, data in (("", original), ("-alt", alternate), ("-page-break", unsupported)):
        paragraph, after = Document(BytesIO(data)).paragraphs
        assert paragraph.text == "See  now" and after.text == "After"
        lines = paragraph._p.xpath("./w:sdt/w:sdtContent/w:r/w:t")
        assert [line.text for line in lines] == ["A😀", "Delta"]
        assert paragraph._p.xpath("./w:del/w:r/w:delText")[0].text == "Hidden"
        path = Path(__file__).with_name(f"physical-inline-multiline-control{suffix}.docx")
        if args.generate:
            path.write_bytes(data)
        elif data != path.read_bytes():
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Fixtures OK: multiline control, lock-only alternate and unsupported page break")
