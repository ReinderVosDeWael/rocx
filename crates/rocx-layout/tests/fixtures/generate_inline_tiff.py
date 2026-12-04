"""Generate baseline RGB TIFF and independently authored DOCX witnesses (#55)."""

import argparse
from io import BytesIO
from pathlib import Path
from struct import pack
from zipfile import ZipFile

from docx import Document
from docx.shared import Pt

from generate_inline_bmp import COLORS, HEIGHT, TYPES, WIDTH, rewrite
from generate_keep_next import base_document, deterministic_docx

MEDIA = "word/media/image1.tiff"


def raster():
    return bytes(
        channel
        for y in range(HEIGHT) for x in range(WIDTH)
        for channel in COLORS[2 * (y >= 8) + (x >= 8)]
    )


def tiff():
    # Classic little-endian TIFF with one IFD and one uncompressed strip.
    tags = 14
    bits = 8 + 2 + tags * 12 + 4
    xres, yres, strip = bits + 6, bits + 14, bits + 22
    data = raster()
    entries = [
        (256, 4, 1, WIDTH), (257, 4, 1, HEIGHT), (258, 3, 3, bits),
        (259, 3, 1, 1), (262, 3, 1, 2), (273, 4, 1, strip), (274, 3, 1, 1),
        (277, 3, 1, 3), (278, 4, 1, HEIGHT), (279, 4, 1, len(data)),
        (282, 5, 1, xres), (283, 5, 1, yres), (284, 3, 1, 1), (296, 3, 1, 2),
    ]
    assert len(entries) == tags
    head = b"II" + pack("<HIH", 42, 8, tags)
    ifd = b"".join(pack("<HHII", *entry) for entry in entries) + pack("<I", 0)
    metadata = pack("<HHHIIII", 8, 8, 8, 72, 1, 72, 1)
    assert len(head + ifd + metadata) == strip
    return head + ifd + metadata + data


def generate():
    doc = base_document("Physical inline baseline RGB TIFF fixture (#55)")
    doc.add_paragraph("Before")
    doc.add_paragraph().add_run().add_picture(BytesIO(tiff()), width=Pt(40), height=Pt(34))
    doc.add_paragraph("After")
    source = deterministic_docx(doc)
    readback = Document(BytesIO(source))
    assert [p.text for p in readback.paragraphs] == ["Before", "", "After"]
    shape, = readback.inline_shapes
    assert (shape.width.pt, shape.height.pt) == (40, 34)
    with ZipFile(BytesIO(source)) as package:
        assert package.read(MEDIA) == tiff()
        assert b'Extension="tiff" ContentType="image/tiff"' in package.read(TYPES)
    return {
        "": source,
        "-truncated": rewrite(source, MEDIA, lambda data: data[:-1]),
        "-wrong-mime": rewrite(source, TYPES, lambda data: data.replace(b"image/tiff", b"image/png")),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for suffix, data in generate().items():
        path = Path(__file__).with_name(f"physical-inline-tiff{suffix}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("TIFF controls reproduce; each rejection changes only its assigned part.")
