"""Independent matching-family and wrong-family locked theme controls."""

import argparse
from io import BytesIO
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx.oxml.ns import qn
from lxml import etree as ET

from generate_locked_final_text import DIR, generate as locked

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
STYLES = "word/styles.xml"
THEME = "word/theme/theme1.xml"


def generate(family, source_bytes=None):
    if source_bytes is None:
        source_bytes = locked("move", spacing=True, complex_size=40, english=True)
    with ZipFile(BytesIO(source_bytes)) as source:
        parts = {name: source.read(name) for name in source.namelist()}
    styles = ET.fromstring(parts[STYLES])
    fonts = styles.find(f"{W}docDefaults/{W}rPrDefault/{W}rPr/{W}rFonts")
    fonts.attrib.clear()
    fonts.attrib.update({
        qn("w:asciiTheme"): "minorHAnsi",
        qn("w:hAnsiTheme"): "minorHAnsi",
        qn("w:eastAsiaTheme"): "minorEastAsia",
        qn("w:cstheme"): "minorBidi",
    })
    theme = ET.fromstring(parts[THEME])
    minor_latin = theme.find(f"{A}themeElements/{A}fontScheme/{A}minorFont/{A}latin")
    minor_latin.set("typeface", family)
    for name, element in ((STYLES, styles), (THEME, theme)):
        parts[name] = ET.tostring(element, encoding="UTF-8", xml_declaration=True, standalone=True)
    out = BytesIO()
    with ZipFile(out, "w") as archive:
        for name, data in sorted(parts.items()):
            entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            archive.writestr(entry, data, ZIP_DEFLATED, compresslevel=9)
    return out.getvalue()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    matching, different = map(generate, ("DejaVu Sans", "Cambria"))
    with ZipFile(BytesIO(matching)) as a, ZipFile(BytesIO(different)) as b:
        assert a.namelist() == b.namelist()
        assert [n for n in a.namelist() if a.read(n) != b.read(n)] == [THEME]
        assert a.read(THEME).replace(b'typeface="DejaVu Sans"', b'typeface="Cambria"') == b.read(THEME)
    for name, data in (("theme-text", matching), ("theme-wrong-face", different)):
        path = DIR / f"physical-locked-weight-{name}.docx"
        if args.generate:
            path.write_bytes(data)
        assert path.read_bytes() == data, path
