"""Generate independent theme-face probes around the synthetic EnglishWitness face."""

import argparse
from io import BytesIO
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from docx import Document
from lxml import etree as ET

from generate_named_language import FIXTURES, TEXT, generate as language_document

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
CT = "{http://schemas.openxmlformats.org/package/2006/content-types}"
FAMILY = "Layout English Witness"
STYLES = "word/styles.xml"
RELS = "word/_rels/document.xml.rels"
CONVENTIONAL = "word/theme/theme1.xml"
SELECTED = "word/theme/selected.xml"
COMPANION = "word/stylesWithEffects.xml"
VARIANTS = (
    "literal", "defaults", "style", "alternate", "missing", "unsupported",
    "dormant-only", "dormant-script",
)
THEME_FONTS = {
    W + "asciiTheme": "minorHAnsi",
    W + "hAnsiTheme": "minorHAnsi",
    W + "eastAsiaTheme": "minorEastAsia",
    W + "cstheme": "minorBidi",
}


def generate(variant):
    with ZipFile(BytesIO(language_document("defaults"))) as source:
        parts = {part: source.read(part) for part in source.namelist()}

    def change(part, update, source=None):
        root = ET.fromstring(parts[source or part])
        update(root)
        parts[part] = ET.tostring(root, encoding="UTF-8", xml_declaration=True, standalone=True)

    def styles(root):
        if variant == "style":
            normal = root.find(f"{W}style[@{W}styleId='Normal']")
            props = ET.SubElement(normal, W + "rPr")
        elif variant == "dormant-only":
            dormant = ET.SubElement(root, W + "style", {
                W + "type": "paragraph", W + "styleId": "DormantTheme",
            })
            ET.SubElement(dormant, W + "name", {W + "val": "Dormant Theme"})
            ET.SubElement(dormant, W + "basedOn", {W + "val": "StoryLeaf"})
            props = ET.SubElement(dormant, W + "rPr")
        else:
            props = root.find(f"{W}docDefaults/{W}rPrDefault/{W}rPr")
        attrs = {W + key: FAMILY for key in ("ascii", "hAnsi")} if variant == "literal" else THEME_FONTS
        props.insert(0, ET.Element(W + "rFonts", attrs))

    def relationships(root):
        (companion,) = (node for node in root if node.get("Type", "").endswith("/stylesWithEffects"))
        root.remove(companion)
        (rel,) = (node for node in root if node.get("Type") == R + "theme")
        if variant == "missing":
            root.remove(rel)
        else:
            rel.set("Target", "theme/selected.xml")

    def manifest(root):
        (companion,) = (node for node in root if node.get("PartName") == "/" + COMPANION)
        root.remove(companion)
        (old,) = (node for node in root if node.get("PartName") == "/" + CONVENTIONAL)
        ET.SubElement(root, CT + "Override", PartName="/" + SELECTED, ContentType=old.get("ContentType"))

    def theme(root):
        scheme = root.find(f"{A}themeElements/{A}fontScheme")
        scheme.find(f"{A}majorFont/{A}latin").set("typeface", "Decoy Major Face")
        scheme.find(f"{A}minorFont/{A}latin").set(
            "typeface", "+mn-lt" if variant == "unsupported" else FAMILY,
        )

    def remove_stories(root):
        for section in root.iter(W + "sectPr"):
            for child in list(section):
                if child.tag in (W + "headerReference", W + "footerReference"):
                    section.remove(child)

    change(STYLES, styles)
    change(RELS, relationships)
    # Leave the conventional Cambria theme present but unrelated in every
    # variant, so guessing a path cannot pass even the missing-theme probe.
    change(SELECTED, theme, source=CONVENTIONAL)
    change("[Content_Types].xml", manifest)
    del parts[COMPANION]
    if variant == "alternate":
        change("word/document.xml", remove_stories)
    if variant == "dormant-script":
        change("word/footer1.xml", lambda root: setattr(next(root.iter(W + "t")), "text", "א"))
    if variant == "dormant-only":
        change("word/footer1.xml", lambda root: next(root.iter(W + "pStyle")).set(W + "val", "DormantTheme"))

    output = BytesIO()
    with ZipFile(output, "w") as archive:
        for part, data in sorted(parts.items()):
            entry = ZipInfo(part, (2000, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o600 << 16
            archive.writestr(entry, data, ZIP_DEFLATED, compresslevel=9)
    return output.getvalue()


def verify(data, variant):
    doc = Document(BytesIO(data))
    assert [p.text for p in doc.paragraphs] == [TEXT, "", "A\nA"]
    assert doc.paragraphs[0].style.base_style.style_id == "Normal"
    (section,) = doc.sections
    assert not section.different_first_page_header_footer
    if variant != "alternate":
        assert section.header.paragraphs[0].text == TEXT
        assert section.first_page_footer.paragraphs[0].text == (
            "א" if variant == "dormant-script" else "A"
        )
        assert section.first_page_footer.paragraphs[0].style.style_id == (
            "DormantTheme" if variant == "dormant-only" else "StoryLeaf"
        )
    with ZipFile(BytesIO(data)) as archive:
        rels = ET.fromstring(archive.read(RELS))
        targets = [node.get("Target") for node in rels if node.get("Type") == R + "theme"]
        assert targets == ([] if variant == "missing" else ["theme/selected.xml"])
        for part, expected in [(CONVENTIONAL, "Cambria"),
                               (SELECTED, "+mn-lt" if variant == "unsupported" else FAMILY)]:
            theme = ET.fromstring(archive.read(part))
            assert theme.find(f".//{A}minorFont/{A}latin").get("typeface") == expected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    for variant in VARIANTS:
        data = generate(variant)
        verify(data, variant)
        path = FIXTURES / f"physical-named-theme-{variant}.docx"
        if args.generate:
            path.write_bytes(data)
        else:
            assert path.read_bytes() == data, path
    print("Named-theme fixtures match generation and independent DOCX readback")


if __name__ == "__main__":
    main()
