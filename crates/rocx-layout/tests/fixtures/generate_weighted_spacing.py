"""Independent authored defaults for a kept weighted row and its split control."""

import argparse
from io import BytesIO
from zipfile import ZipFile

from docx import Document

from generate_keep_next import deterministic_docx
from generate_weight_pair_cells import DIR, generate as weighted, node


def generate(kept):
    doc = Document(BytesIO(weighted("1", centered=True, look=True, margins="inherited")))
    defaults = doc.styles.element.xpath("./w:docDefaults")[0]
    para, props = node("pPrDefault"), node("pPr")
    props.append(node("spacing", after="200", line="276", lineRule="auto"))
    para.append(props)
    defaults.append(para)
    if not kept:
        row = doc.tables[0].rows[0]._tr
        row.remove(row.trPr)
    return deterministic_docx(doc)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    kept, omitted = generate(True), generate(False)
    with ZipFile(BytesIO(kept)) as a, ZipFile(BytesIO(omitted)) as b:
        main = "word/document.xml"
        assert a.namelist() == b.namelist()
        assert [n for n in a.namelist() if a.read(n) != b.read(n)] == [main]
        assert a.read(main).replace(b"<w:trPr><w:cantSplit/></w:trPr>", b"", 1) == b.read(main)
    for case, data in (("spaced-kept", kept), ("spaced-omitted", omitted)):
        path = DIR / f"physical-weight-cell-{case}.docx"
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data, path
