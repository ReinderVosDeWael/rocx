"""Generate explicit restart trigger variants of the nine-level list."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document

from generate_decimal_lists import add
from generate_deep_decimal_lists import BODY, generate as generate_deep
from generate_keep_next import deterministic_docx

MODES = ("never", "custom", "invalid", "missing-parent")
TRIGGERS = {"custom": 7, "invalid": 9}
HERE = Path(__file__).resolve().parent


def generate(mode):
    doc = Document(BytesIO(generate_deep(3)))
    level, = doc.part.numbering_part.element.xpath("w:abstractNum/w:lvl[@w:ilvl='8']")
    restart = add(level, "lvlRestart", val=TRIGGERS.get(mode, 0))
    level.insert(2, restart)
    if mode == "missing-parent":
        # The previous branch used depth 8, but this branch never visits depths 6–7.
        doc.paragraphs[13]._p.pPr.numPr.ilvl.val = 5
    return deterministic_docx(doc)


def verify(data, mode):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == [text for text, _, _ in BODY]
    assert doc.part.numbering_part.element.xpath("w:abstractNum/w:lvl[@w:ilvl='8']/w:lvlRestart/@w:val") == [
        str(TRIGGERS.get(mode, 0))
    ]
    assert doc.paragraphs[13]._p.pPr.numPr.ilvl.val == (5 if mode == "missing-parent" else 7)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    baseline = generate("never")
    for mode in MODES:
        data = generate(mode)
        verify(data, mode)
        with ZipFile(BytesIO(baseline)) as base, ZipFile(BytesIO(data)) as variant:
            assert base.namelist() == variant.namelist()
            changed = [n for n in base.namelist() if base.read(n) != variant.read(n)]
            assert changed == {
                "never": [], "custom": ["word/numbering.xml"], "invalid": ["word/numbering.xml"],
                "missing-parent": ["word/document.xml"],
            }[mode]
        path = HERE / f"physical-numbering-restart-{mode}.docx"
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("Explicit list restart controls reproduce with exact untouched parts.")
