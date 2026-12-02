"""Generate the guarded literal bullet counterpart to the direct decimal fixture."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document

from generate_decimal_lists import BODY, FIXTURE as DECIMAL, check, generate

FIXTURE = Path(__file__).with_name("physical-bullet-lists.docx")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    generated = generate("bullet", label="•", tab="left")
    data = generated if args.generate else FIXTURE.read_bytes()
    check(data, generated, "reproducible package")
    doc = Document(BytesIO(data))
    check([p.text for p in doc.paragraphs], [text for text, _ in BODY], "body text")
    with ZipFile(DECIMAL) as decimal, ZipFile(BytesIO(data)) as bullets:
        check(bullets.testzip(), None, "ZIP CRC")
        check(bullets.namelist(), decimal.namelist(), "package members")
        for name in decimal.namelist():
            expected = decimal.read(name)
            if name == "word/numbering.xml":
                expected = expected.replace(b'w:val="decimal"', b'w:val="bullet"')
                expected = expected.replace(b'w:val="%1."', 'w:val="•"'.encode())
                expected = expected.replace(b'w:val="num"', b'w:val="left"')
            check(bullets.read(name), expected, name)
    if args.generate:
        FIXTURE.write_bytes(data)
    print("Fixture OK: only numbering format, label, and tab token differ")


if __name__ == "__main__":
    main()
