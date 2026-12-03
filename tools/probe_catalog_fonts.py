"""Read-only #45 witness for five unchanged Rust all-features DOCX outputs."""

import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import subprocess
import xml.etree.ElementTree as ET
from zipfile import ZipFile

from docx import Document

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
R = "{" + REL + "}"
STYLES_EFFECTS = "http://schemas.microsoft.com/office/2007/relationships/stylesWithEffects"
VARIANTS = (
    "header-source",
    "header-first-shared",
    "header-first-local",
    "footer-even",
    "story-blocks",
)
FONTS = {
    W + "asciiTheme": "minorHAnsi",
    W + "hAnsiTheme": "minorHAnsi",
    W + "eastAsiaTheme": "minorEastAsia",
    W + "cstheme": "minorBidi",
}
LANGUAGE = {"val": "en-US", "eastAsia": "en-US", "bidi": "ar-SA"}
SIZED_ERROR = "styles: unsupported inherited run property w:rFonts"
NAMED_ERROR = 'body block 0: unknown theme font "Cambria"'
RELABELED_ERROR = 'body block 0: supplied font bytes do not verify theme family "Cambria"'
ROOT = Path(__file__).resolve().parents[1]


def inspect(path):
    document = Document(path)
    assert len(document.sections) == 2
    assert [p.style.style_id for p in document.paragraphs] == ["Normal"] * 3
    with ZipFile(path) as package:
        def xml(part):
            return ET.fromstring(package.read(part))

        def target(rel):
            return str(PurePosixPath("word") / rel.get("Target"))

        relations = list(xml("word/_rels/document.xml.rels"))
        by_id = {rel.get("Id"): rel for rel in relations}

        def resource(kind):
            relationship_type = STYLES_EFFECTS if kind == "stylesWithEffects" else f"{REL}/{kind}"
            (rel,) = [rel for rel in relations if rel.get("Type") == relationship_type]
            return target(rel)

        styles_part = resource("styles")
        styles = xml(styles_part)
        defaults = f"./{W}docDefaults/{W}rPrDefault/{W}rPr"
        for catalog in (styles, xml(resource("stylesWithEffects"))):
            props = catalog.find(defaults)
            assert props.find(W + "rFonts").attrib == FONTS
            assert props.find(W + "sz").get(W + "val") == "22"
            assert props.find(W + "szCs").get(W + "val") == "22"
            (language,) = props.findall(W + "lang")
            assert language.attrib == {W + key: value for key, value in LANGUAGE.items()}
        spacing = styles.find(f"./{W}docDefaults/{W}pPrDefault/{W}pPr/{W}spacing")
        assert spacing.attrib == {W + "after": "200", W + "line": "276", W + "lineRule": "auto"}
        by_style = {style.get(W + "styleId"): style for style in styles.findall(W + "style")}
        assert by_style["Normal"].find(W + "pPr") is None
        for name in ("Normal", "Header", "Footer", "DefaultParagraphFont"):
            style = by_style[name]
            assert style.find(W + "rPr") is None
            base = style.find(W + "basedOn")
            assert (None if base is None else base.get(W + "val")) == (
                "Normal" if name in ("Header", "Footer") else None
            )
        theme_part = resource("theme")
        fonts = xml(theme_part).find(f".//{A}minorFont")
        assert [fonts.find(A + key).get("typeface") for key in ("latin", "ea", "cs")] == [
            "Cambria", "", "",
        ]
        assert not any(
            node.tag.startswith(W + "embed") for node in xml(resource("fontTable")).iter()
        )
        settings = xml(resource("settings"))
        assert settings.find(W + "evenAndOddHeaders").attrib == {}
        assert settings.find(W + "themeFontLang").attrib == {
            W + "val": "en-US", W + "eastAsia": "ja-JP",
        }
        for tag in ("autoHyphenation", "noLineBreaksAfter", "noLineBreaksBefore", "strictFirstAndLastChars"):
            assert settings.find(W + tag) is None, tag

        main = xml("word/document.xml")
        sections = []
        for section in main.iter(W + "sectPr"):
            assert section.find(W + "titlePg") is None
            refs = {}
            for node in section:
                if node.tag in (W + "headerReference", W + "footerReference"):
                    kind = node.tag.removeprefix(W).removesuffix("Reference")
                    key = f"{kind}/{node.get(W + 'type')}"
                    assert key not in refs
                    rel = by_id[node.get(R + "id")]
                    assert rel.get("Type") == f"{REL}/{kind}"
                    refs[key] = target(rel)
            sections.append(refs)
        assert set(sections[0]) == {
            f"{kind}/{slot}" for kind in ("header", "footer") for slot in ("default", "even", "first")
        }
        for part in sorted({"word/document.xml", *(p for refs in sections for p in refs.values())}):
            root = xml(part)
            for tag in (
                "rFonts", "rStyle", "lang", "rtl", "bidi", "cs", "sym", "softHyphen",
                "noBreakHyphen", "kinsoku", "wordWrap", "overflowPunct", "topLinePunct",
                "autoSpaceDE", "autoSpaceDN",
            ):
                assert next(root.iter(W + tag), None) is None, (part, tag)
            for paragraph in root.iter(W + "p"):
                text = "".join(t.text or "" for t in paragraph.iter(W + "t"))
                assert all(" " <= c <= "~" for c in text), (part, text)
                style = paragraph.find(f"./{W}pPr/{W}pStyle")
                if style is not None:
                    assert not text and style.get(W + "val") == {
                        W + "hdr": "Header", W + "ftr": "Footer",
                    }[root.tag]
        return {
            "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
            "styles_part": styles_part,
            "inherited_language": LANGUAGE,
            "theme_part": theme_part,
            "minor_latin": "Cambria",
            "authored_story_references": sections,
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalog_dir", type=Path, help="existing all_features-rust.*.docx outputs")
    parser.add_argument("--example-dir", type=Path, default=Path("target/debug/examples"))
    parser.add_argument("--wasm-glue", type=Path, help="also verify installed Python and Wasm admission")
    args = parser.parse_args()
    fonts = ROOT / "crates/rocx-layout/tests/fonts"
    primary = fonts / "DejaVuSans-subset.ttf"
    alternate = fonts / "NotoSans-subset.ttf"
    artifacts = [args.catalog_dir / f"all_features-rust.{name}.docx" for name in VARIANTS]
    sized = json.loads(
        subprocess.check_output([args.example_dir / "catalog_admission", primary, *artifacts])
    )
    assert len(sized) == len(artifacts)
    report = {}
    for name, path, result in zip(VARIANTS, artifacts, sized, strict=True):
        details = inspect(path)
        named = json.loads(subprocess.check_output([
            args.example_dir / "direct_font_pages", primary, alternate, path,
            "--writer-sectioned-diagnostic",
        ]))
        relabeled = json.loads(subprocess.check_output([
            args.example_dir / "direct_font_pages", primary, alternate, path,
            "--writer-sectioned-diagnostic", "--primary-family", "Cambria",
        ]))
        assert result["artifact"] == str(path)
        assert result["status"] == "rejected" and result["diagnostic"] == SIZED_ERROR
        assert named == NAMED_ERROR
        assert relabeled == RELABELED_ERROR
        report[name] = {
            **details, "sized": result["diagnostic"], "named": named,
            "named_with_relabeled_bytes": relabeled,
        }
    if args.wasm_glue:
        check_consumers(args.wasm_glue, primary, alternate, artifacts)
        report = {"hosts": ["native Rust", "installed Python", "Node/Wasm"], "variants": report}
    print(json.dumps(report, indent=2))


def check_consumers(glue, primary, alternate, artifacts):
    from rocx_layout import LayoutSession

    for extra, expected in (([], SIZED_ERROR), (["--named", alternate], NAMED_ERROR)):
        wasm = json.loads(subprocess.check_output([
            "node", ROOT / "javascript/experimental-layout/catalog-admission.mjs",
            glue, primary, *extra, *artifacts,
        ]))
        assert wasm == [
            {"artifact": str(path), "status": "rejected", "diagnostic": expected} for path in artifacts
        ]
        for path in artifacts:
            if extra:
                session = LayoutSession.with_direct_fonts(
                    "DejaVu Sans", primary.read_bytes(),
                    "Layout Alternate", alternate.read_bytes(), 768,
                )
                open_doc = session.open_direct_font_section_pages
            else:
                session = LayoutSession(primary.read_bytes(), 768)
                open_doc = session.open_sized_section_pages
            try:
                open_doc(path.read_bytes())
            except ValueError as error:
                assert str(error) == expected, (path, error)
            else:
                raise AssertionError(f"{path} unexpectedly admitted")


if __name__ == "__main__":
    main()
