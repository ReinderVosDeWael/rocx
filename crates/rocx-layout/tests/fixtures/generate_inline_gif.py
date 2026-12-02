"""Generate and independently verify the guarded inline GIF fixtures."""

import argparse
from io import BytesIO
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml.ns import qn
from docx.shared import Pt
from PIL import Image

from generate_inline_jpeg import CT, MAIN_RELS, REL, TYPES, rewrite
from generate_keep_next import base_document, deterministic_docx

MEDIA = "word/media/image1.gif"
LEFT = (24, 96, 180)
RIGHT = (224, 104, 48)


def generate():
    frame = Image.new("RGB", (16, 16), LEFT)
    frame.paste(RIGHT, (8, 0, 16, 16))
    bitmap = BytesIO()
    frame.save(bitmap, format="GIF", interlace=False)
    bitmap.seek(0)
    doc = base_document("Physical inline GIF fixture (#55)")
    doc.add_paragraph("Before")
    doc.add_paragraph().add_run().add_picture(bitmap, width=Pt(40), height=Pt(34))
    doc.add_paragraph("After")
    original = deterministic_docx(doc)
    animated = BytesIO()
    frame.save(animated, format="GIF", save_all=True, duration=100, loop=0,
               append_images=[Image.new("RGB", frame.size, "black")])
    return original, bitmap.getvalue(), animated.getvalue()


def verify(data, media, animated):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == ["Before", "", "After"]
    shape, = doc.inline_shapes
    assert (shape.width.pt, shape.height.pt) == (40, 34)
    blip, = shape._inline.xpath(".//a:blip")
    with ZipFile(BytesIO(data)) as package:
        assert package.testzip() is None
        assert package.read(MEDIA) == media
        rel, = ET.fromstring(package.read(MAIN_RELS)).findall(
            f"{REL}Relationship[@Type='{RT.IMAGE}']"
        )
        assert rel.attrib == {"Id": blip.get(qn("r:embed")), "Target": "media/image1.gif",
                              "Type": RT.IMAGE}
        mime, = ET.fromstring(package.read(TYPES)).findall(f"{CT}Default[@Extension='gif']")
        assert mime.get("ContentType") == "image/gif"
    with Image.open(BytesIO(media)) as image:
        assert (image.format, image.size, image.n_frames) == ("GIF", (16, 16), 1)
        rgb = image.convert("RGB")
        assert rgb.getpixel((3, 8)) == LEFT and rgb.getpixel((12, 8)) == RIGHT
    with Image.open(BytesIO(animated)) as image:
        assert image.format == "GIF" and image.n_frames == 2


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    original, media, animated = generate()
    verify(original, media, animated)
    for suffix, data in {
        "": original,
        "-animated": rewrite(original, MEDIA, lambda _: animated),
        "-truncated": rewrite(original, MEDIA, lambda b: b[:-4]),
        "-wrong-mime": rewrite(original, TYPES, lambda b: b.replace(b"image/gif", b"image/png")),
    }.items():
        fixture = Path(__file__).with_name(f"physical-inline-gif{suffix}.docx")
        if args.generate:
            fixture.write_bytes(data)
        elif fixture.read_bytes() != data:
            parser.exit(1, f"{fixture.name}: bytes differ from independent regeneration\n")
    print("Fixtures OK: static GIF and animated, truncated, and misdeclared controls")


if __name__ == "__main__":
    main()
