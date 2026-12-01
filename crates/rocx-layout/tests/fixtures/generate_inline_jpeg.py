"""Generate and verify the independent inline JPEG fixture and two rejection controls."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml.ns import qn
from docx.shared import Pt
from PIL import Image

from generate_keep_next import base_document, deterministic_docx

IMAGE = "word/media/image1.jpg"
TYPES = "[Content_Types].xml"
MAIN_RELS = "word/_rels/document.xml.rels"
CT = "{http://schemas.openxmlformats.org/package/2006/content-types}"
REL = "{http://schemas.openxmlformats.org/package/2006/relationships}"


def generate():
    bitmap = BytesIO()
    Image.new("RGB", (16, 16), (24, 96, 180)).save(
        bitmap, format="JPEG", quality=90, subsampling=0, progressive=False
    )
    bitmap.seek(0)
    doc = base_document("Physical inline JPEG fixture (#55)")
    doc.add_paragraph("Before")
    doc.add_paragraph().add_run().add_picture(bitmap, width=Pt(40), height=Pt(34))
    doc.add_paragraph("After")
    return deterministic_docx(doc), bitmap.getvalue()


def rewrite(data, path, replace):
    output = BytesIO()
    with ZipFile(BytesIO(data)) as source, ZipFile(output, "w") as target:
        for entry in source.infolist():
            payload = source.read(entry)
            target.writestr(entry, replace(payload) if entry.filename == path else payload,
                            ZIP_DEFLATED, compresslevel=9)
    return output.getvalue()


def verify(data, media):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "", "After"]
    shape, = doc.inline_shapes
    assert (shape.width.pt, shape.height.pt) == (40, 34)
    assert shape._inline.tag == qn("wp:inline")
    blip, = shape._inline.xpath(".//a:blip")
    embed = blip.get(qn("r:embed"))
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        assert package.read(IMAGE) == media
        rel, = ET.fromstring(package.read(MAIN_RELS)).findall(
            f"{REL}Relationship[@Type='{RT.IMAGE}']"
        )
        assert rel.attrib == {"Id": embed, "Target": "media/image1.jpg", "Type": RT.IMAGE}
        mime, = ET.fromstring(package.read(TYPES)).findall(f"{CT}Default[@Extension='jpg']")
        assert mime.get("ContentType") == "image/jpeg"
    with Image.open(BytesIO(media)) as image:
        assert (image.format, image.mode, image.size) == ("JPEG", "RGB", (16, 16))
        assert not image.info.get("progressive")
        assert all(abs(a - b) <= 2 for a, b in zip(image.getpixel((8, 8)), (24, 96, 180)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    original, media = generate()
    verify(original, media)
    variants = {
        "": original,
        "-wrong-mime": rewrite(original, TYPES, lambda b: b.replace(b"image/jpeg", b"image/png")),
        # Preserve the JPEG frame header, but cut the scan and its final marker.
        "-truncated": rewrite(original, IMAGE, lambda b: b[:b.index(b"\xff\xda") + 8]),
    }
    for suffix, data in variants.items():
        fixture = Path(__file__).with_name(f"physical-inline-jpeg{suffix}.docx")
        if args.generate:
            fixture.write_bytes(data)
        elif fixture.read_bytes() != data:
            parser.exit(1, f"{fixture.name}: bytes differ from independent regeneration\n")
    print("Fixtures OK: reproducible inline JPEG and two misdeclared or malformed controls")


if __name__ == "__main__":
    main()
