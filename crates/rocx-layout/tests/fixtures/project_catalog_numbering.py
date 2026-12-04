"""Isolate numbered paragraphs from generated catalogs without changing numbering XML."""

import argparse
from copy import deepcopy
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml.ns import qn
from docx.shared import Twips

from generate_keep_next import base_document, deterministic_docx

PROJECTIONS = {
    "deep": {60}, "bullets": {61, 62, 63}, "bullets-tab-480": {61, 62, 63},
    "replacement": {9049}, "replacement-ascii": {9049},
}
PART = "word/numbering.xml"
STYLE_IDS = {"Heading1", "Heading2", "CatalogBullets", "ReviewedList"}


def numbered(doc, ids):
    for paragraph in doc.paragraphs:
        props = paragraph._p.pPr
        if props is not None and props.numPr is not None:
            ref = props.numPr
            if ref.numId is not None and ref.numId.val in ids:
                assert ref.ilvl is not None
                yield paragraph, ref


def body_text(paragraph, mode):
    if mode == "replacement-ascii":
        # The qualification face does not contain the original emoji.
        return paragraph.text.replace("📝", "[note]")
    return paragraph.text


def project(source, mode):
    original = Document(source)
    result = base_document(f"Catalog numbering projection: {mode}")
    result.sections[0].page_width = Twips(10000)
    result.sections[0].page_height = Twips(2200)
    if mode == "bullets-tab-480":
        result.settings.element.find(qn("w:defaultTabStop")).set(qn("w:val"), "480")
    ids = PROJECTIONS[mode]
    selected = list(numbered(original, ids))
    assert {ref.numId.val for _, ref in selected} == ids
    for paragraph, ref in selected:
        # This is an independent plain body that isolates each exact direct
        # numPr. It does not carry original paragraph/run formatting.
        output = result.add_paragraph(body_text(paragraph, mode))
        output._p.get_or_add_pPr().append(deepcopy(ref))
    for style in original.styles.element:
        key = style.get(qn("w:styleId"))
        if key in STYLE_IDS:
            for old in list(result.styles.element):
                if old.get(qn("w:styleId")) == key:
                    result.styles.element.remove(old)
            result.styles.element.append(deepcopy(style))

    encoded = BytesIO()
    with ZipFile(source) as catalog, ZipFile(BytesIO(deterministic_docx(result))) as base:
        numbering = catalog.read(PART)
        with ZipFile(encoded, "w") as out:
            for item in base.infolist():
                out.writestr(item, numbering if item.filename == PART else base.read(item.filename))
    data = encoded.getvalue()
    with ZipFile(BytesIO(data)) as out:
        assert out.read(PART) == numbering
    reopened = Document(BytesIO(data))
    assert [(p.text, n.numId.val, n.ilvl.val) for p, n in numbered(reopened, ids)] == [
        (body_text(p, mode), n.numId.val, n.ilvl.val) for p, n in selected
    ]
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalog", type=Path)
    parser.add_argument("resource_edit_catalog", type=Path)
    parser.add_argument("output_directory", type=Path)
    args = parser.parse_args()
    for mode in PROJECTIONS:
        input_path = args.resource_edit_catalog if mode.startswith("replacement") else args.catalog
        data = project(input_path, mode)
        output = args.output_directory / f"physical-catalog-numbering-{mode}.docx"
        output.write_bytes(data)
        print(output)
