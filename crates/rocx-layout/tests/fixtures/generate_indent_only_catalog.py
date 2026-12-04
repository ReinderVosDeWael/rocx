"""Widen the harness margin, then isolate catalog numId 60's label-run formats."""

import argparse
from io import BytesIO
from pathlib import Path
import re
from zipfile import ZipFile

from docx import Document

HERE = Path(__file__).resolve().parent


def generate():
    source = (HERE / "physical-catalog-numbering-deep.docx").read_bytes()
    def label_properties(data):
        numbering = Document(BytesIO(data)).part.numbering_part.element
        instance, = numbering.xpath("w:num[@w:numId='60']")
        abstract_id, = instance.xpath("w:abstractNumId/@w:val")
        return (
            numbering.xpath(f"w:abstractNum[@w:abstractNumId='{abstract_id}']/w:lvl[@w:ilvl='0']/w:rPr"),
            instance.xpath("w:lvlOverride[@w:ilvl='0']/w:lvl/w:rPr"),
        )

    assert tuple(map(len, label_properties(source))) == (1, 1)
    def replace(data, part, edit):
        out = BytesIO()
        with ZipFile(BytesIO(data)) as original, ZipFile(out, "w") as modified:
            for info in original.infolist():
                payload = original.read(info)
                modified.writestr(info, edit(payload) if info.filename == part else payload)
        changed = out.getvalue()
        with ZipFile(BytesIO(data)) as original, ZipFile(BytesIO(changed)) as modified:
            assert original.namelist() == modified.namelist()
            assert [n for n in original.namelist() if original.read(n) != modified.read(n)] == [part]
        return changed

    def widen(payload):
        updated, count = re.subn(rb'(<w:pgMar [^>]*\bw:left=")200(")', rb'\g<1>400\2', payload)
        assert count == 1
        return updated

    def unstyle(payload):
        for rpr in (
            b'<w:rPr><w:b w:val="1"/></w:rPr>',
            b'<w:rPr><w:b w:val="0"/><w:i w:val="1"/></w:rPr>',
        ):
            assert payload.count(rpr) == 1
            payload = payload.replace(rpr, b"", 1)
        return payload

    wide = replace(source, "word/document.xml", widen)
    unstyled = replace(wide, "word/numbering.xml", unstyle)
    assert Document(BytesIO(wide)).sections[0].left_margin.pt == 20
    assert label_properties(unstyled) == ([], [])
    return {"wide": wide, "wide-unstyled": unstyled}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for mode, data in generate().items():
        path = HERE / f"physical-catalog-numbering-deep-{mode}.docx"
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration")
    print("Wider-margin and unstyled catalog controls reproduce.")
