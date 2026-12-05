"""Build a terminal locked cache beside an independent tracked paragraph."""

import argparse
from io import BytesIO
import re
from zipfile import ZipFile

from docx import Document

from generate_keep_next import deterministic_docx
from generate_weight_pair_controls import CASES, DIR, generate as locked, node


def generate(mode, spacing=False, complex_size=None, english=False):
    doc = Document(BytesIO(locked(*CASES["terminal"])))
    paragraph = doc.paragraphs[-1].insert_paragraph_before("Lead ")
    result = paragraph.add_run("new")
    if mode == "tracked":
        insertion = node("ins", id="10", author="Reviewer")
        insertion.append(result._r)
        paragraph._p.append(insertion)
        deletion = node("del", id="11", author="Reviewer")
        run = node("r")
        stored = node("delText")
        stored.text = "obsolete"
        run.append(stored)
        deletion.append(run)
        paragraph._p.append(deletion)
    elif mode == "move":
        stamp = "2026-11-19T00:00:00Z"
        for tag, ids in (("moveFrom", (12, 13)), ("moveTo", (14, 15))):
            start = node(f"{tag}RangeStart", id=str(ids[0]), name="FinalTextMove",
                         author="Reviewer", date=stamp)
            wrapper = node(tag, id=str(ids[1]), author="Reviewer", date=stamp)
            end = node(f"{tag}RangeEnd", id=str(ids[0]))
            if tag == "moveFrom":
                run = node("r")
                text = node("t")
                text.text = "new"
                run.append(text)
                lead = paragraph.runs[0]._r
                lead.addprevious(start)
                lead.addprevious(wrapper)
                lead.addprevious(end)
                wrapper.append(run)
            else:
                wrapper.append(result._r)
                paragraph._p.extend((start, wrapper, end))
    if spacing:
        defaults = doc.styles.element.xpath("./w:docDefaults")[0]
        p_default, p_props = (node(tag) for tag in ("pPrDefault", "pPr"))
        p_props.append(node("spacing", after="200", line="276", lineRule="auto"))
        p_default.append(p_props)
        defaults.append(p_default)
    if complex_size is not None:
        props = doc.styles.element.xpath("./w:docDefaults/w:rPrDefault/w:rPr")[0]
        props.append(node("szCs", val=str(complex_size)))
    if english:
        props = doc.styles.element.xpath("./w:docDefaults/w:rPrDefault/w:rPr")[0]
        props.append(node("lang", val="en-US", eastAsia="en-US", bidi="ar-SA"))
    return deterministic_docx(doc)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    plain, tracked, move = map(generate, ("plain", "tracked", "move"))
    spaced = generate("move", spacing=True)
    metadata = generate("move", spacing=True, complex_size=40)
    english = generate("move", spacing=True, complex_size=40, english=True)
    for name, data in (
        ("final-text", plain), ("tracked-text", tracked), ("moved-text", move),
        ("spaced-text", spaced), ("metadata-text", metadata), ("english-text", english)
    ):
        path = DIR / f"physical-locked-weight-{name}.docx"
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data, path
    with ZipFile(BytesIO(plain)) as a, ZipFile(BytesIO(tracked)) as b:
        main = "word/document.xml"
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [main]
        assert b.read(main).replace(b'<w:ins w:id="10" w:author="Reviewer">', b"").replace(
            b'</w:ins><w:del w:id="11" w:author="Reviewer"><w:r>'
            b"<w:delText>obsolete</w:delText></w:r></w:del>", b""
        ) == a.read(main)
    with ZipFile(BytesIO(plain)) as a, ZipFile(BytesIO(move)) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [main]
        final = re.sub(rb"<w:move(?:From|To)Range(?:Start|End)\b[^>]*/>", b"", b.read(main))
        final = re.sub(rb"<w:moveFrom\b[^>]*>.*?</w:moveFrom>", b"", final)
        final = re.sub(rb"<w:moveTo\b[^>]*>|</w:moveTo>", b"", final)
        assert final == a.read(main)
    with ZipFile(BytesIO(move)) as a, ZipFile(BytesIO(spaced)) as b:
        styles = "word/styles.xml"
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [styles]
        props = b'<w:pPrDefault><w:pPr><w:spacing w:after="200" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault>'
        assert b.read(styles).replace(props, b"") == a.read(styles)
    with ZipFile(BytesIO(spaced)) as a, ZipFile(BytesIO(metadata)) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [styles]
        assert b.read(styles).replace(b'<w:szCs w:val="40"/>', b"") == a.read(styles)
    with ZipFile(BytesIO(metadata)) as a, ZipFile(BytesIO(english)) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [styles]
        assert b.read(styles).replace(b'<w:lang w:val="en-US" w:eastAsia="en-US" w:bidi="ar-SA"/>', b"") == a.read(styles)
