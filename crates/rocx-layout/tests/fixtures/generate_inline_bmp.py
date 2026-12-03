"""Generate an independently authored BMP drawing and package rejection controls."""

import argparse
from io import BytesIO
from pathlib import Path
import struct
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.shared import Pt

from generate_keep_next import base_document, deterministic_docx

MEDIA = "word/media/image1.bmp"
TYPES = "[Content_Types].xml"
RELS = "word/_rels/document.xml.rels"
WIDTH, HEIGHT = 17, 16
COLORS = ((24, 96, 180), (224, 104, 48), (40, 144, 72), (144, 48, 112))


def bitmap():
    rows = bytearray()
    for y in reversed(range(HEIGHT)):  # BMP rows are bottom-up.
        for x in range(WIDTH):
            r, g, b = COLORS[2 * (y >= 8) + (x >= 8)]
            rows.extend((b, g, r))
        rows.append(0)  # 17 × 3 = 51 bytes; the stride is 52.
    file_header = struct.pack("<2sIHHI", b"BM", 54 + len(rows), 0, 0, 54)
    dib = struct.pack("<IiiHHIIiiII", 40, WIDTH, HEIGHT, 1, 24, 0, len(rows), 2835, 2835, 0, 0)
    return file_header + dib + rows


def generate():
    image = bitmap()
    doc = base_document("Physical inline BMP fixture (#55)")
    doc.add_paragraph("Before")
    doc.add_paragraph().add_run().add_picture(BytesIO(image), width=Pt(40), height=Pt(34))
    doc.add_paragraph("After")
    return deterministic_docx(doc)


def rewrite(data, part, change):
    result = BytesIO()
    with ZipFile(BytesIO(data)) as a, ZipFile(result, "w") as b:
        for item in a.infolist():
            payload = a.read(item)
            b.writestr(item, change(payload) if item.filename == part else payload,
                       ZIP_DEFLATED, compresslevel=9)
    with ZipFile(BytesIO(data)) as a, ZipFile(BytesIO(result.getvalue())) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [part]
    return result.getvalue()


def verify(source):
    doc = Document(BytesIO(source))
    assert [p.text for p in doc.paragraphs] == ["Before", "", "After"]
    shape, = doc.inline_shapes
    assert (shape.width.pt, shape.height.pt) == (40, 34)
    with ZipFile(BytesIO(source)) as archive:
        assert archive.testzip() is None and archive.read(MEDIA) == bitmap()
        rel, = [n for n in ET.fromstring(archive.read(RELS)) if n.get("Type") == RT.IMAGE]
        assert rel.get("Target") == "media/image1.bmp" and rel.get("TargetMode") is None
        mime, = [n for n in ET.fromstring(archive.read(TYPES)) if n.get("Extension") == "bmp"]
        assert mime.get("ContentType") == "image/bmp"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    source = generate()
    verify(source)
    for suffix, data in {
        "": source,
        "-truncated": rewrite(source, MEDIA, lambda b: b[:-1]),
        "-wrong-mime": rewrite(source, TYPES, lambda b: b.replace(b"image/bmp", b"image/png")),
    }.items():
        path = Path(__file__).with_name(f"physical-inline-bmp{suffix}.docx")
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data
    print("BMP DOCX fixtures are reproducible; each rejection changes only its assigned part.")


if __name__ == "__main__":
    main()
