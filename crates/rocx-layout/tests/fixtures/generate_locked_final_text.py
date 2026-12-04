"""Build a terminal locked cache beside an independent tracked paragraph."""

import argparse
from io import BytesIO
from zipfile import ZipFile

from docx import Document

from generate_keep_next import deterministic_docx
from generate_weight_pair_controls import CASES, DIR, generate as locked, node


def generate(tracked):
    doc = Document(BytesIO(locked(*CASES["terminal"])))
    paragraph = doc.paragraphs[-1].insert_paragraph_before("Lead ")
    result = paragraph.add_run("new")
    if tracked:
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
    return deterministic_docx(doc)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    plain, tracked = generate(False), generate(True)
    for name, data in (("final-text", plain), ("tracked-text", tracked)):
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
