"""Measure Writer PDF word boxes for an export and isolated kern derivatives."""

from copy import copy
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from docx import Document


HERE = Path(__file__).resolve().parent
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
WORD = "AVAVAVAVAVAV"
STYLES = "word/styles.xml"
WRITER = "LibreOffice 25.8.7.3 580(Build:3)"
FONT_SHA = "ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280"
ENV = {**os.environ, "LC_ALL": "C.UTF-8", "TZ": "UTC"}


def writer(scratch, key, source, out_filter):
    subprocess.run(
        ["libreoffice", f"-env:UserInstallation={(scratch / key).as_uri()}",
         "--headless", "--convert-to", out_filter, "--outdir", scratch, source],
        check=True, env=ENV,
    )


def payloads(path):
    with ZipFile(path) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def measure(scratch, source):
    writer(scratch, f"profile-pdf-{source.stem}", source, "pdf:writer_pdf_Export")
    pdf = source.with_suffix(".pdf")
    root = ET.fromstring(subprocess.check_output(["pdftotext", "-bbox", pdf, "-"]))
    word, = (node for node in root.findall(".//{*}word") if node.text == WORD)
    return tuple(float(word.attrib[side]) for side in ("xMin", "xMax"))


def main():
    assert subprocess.check_output(["libreoffice", "--version"], env=ENV, text=True).strip() == WRITER
    font = Path(subprocess.check_output(["fc-match", "-f", "%{file}", "DejaVu Sans"],
                                       text=True, env=ENV))
    assert hashlib.sha256(font.read_bytes()).hexdigest() == FONT_SHA, font
    preferred = Path("/tmp/opencode")
    with tempfile.TemporaryDirectory(prefix="rocx-kern-probe.", dir=preferred if preferred.is_dir() else None) as tmp:
        scratch = Path(tmp)
        fodt = scratch / "pairs.fodt"
        base = (HERE / "writer-single-column.fodt").read_text()
        original = "The orchard gate opens at dawn."
        assert base.count(original) == 1
        fodt.write_text(base.replace(original, WORD))
        writer(scratch, "profile-export", fodt, "docx:Office Open XML Text")
        exported = fodt.with_suffix(".docx")
        original_parts = payloads(exported)
        styles = original_parts[STYLES]
        root = ET.fromstring(styles)
        defaults = root.find(f"./{W}docDefaults/{W}rPrDefault/{W}rPr")
        normal, = (node for node in root.findall(f"./{W}style")
                   if node.get(f"{W}styleId") == "Normal")
        for props in (defaults, normal.find(f"./{W}rPr")):
            assert props.find(f"./{W}kern").get(f"{W}val") == "2"
            assert props.find(f"./{W}sz").get(f"{W}val") == "24"
        assert styles.count(b'<w:kern w:val="2"/>') == 2
        results = {}
        for threshold in (2, 24, 25, 200, 0):
            path = exported
            if threshold != 2:
                path = scratch / f"derivative-{threshold}.docx"
                changed = styles.replace(b'<w:kern w:val="2"/>',
                                         f'<w:kern w:val="{threshold}"/>'.encode())
                with ZipFile(exported) as before, ZipFile(path, "w") as after:
                    for entry in before.infolist():
                        data = changed if entry.filename == STYLES else original_parts[entry.filename]
                        after.writestr(copy(entry), data)
                assert payloads(path) == {**original_parts, STYLES: changed}
            doc = Document(path)
            assert doc.paragraphs[0].text == WORD and doc.paragraphs[0].style.style_id == "Normal"
            assert all(run.font.size is None for run in doc.paragraphs[0].runs)
            results[threshold] = measure(scratch, path)
            left, right = results[threshold]
            print(f"{path.name}: kern={threshold:3d}  xMin={left:.6f}  xMax={right:.6f}  width={right-left:.6f} pt")
        assert results[2] == results[24] == results[25] == results[200]
        assert results[0][0] == results[2][0] and results[0][1] > results[2][1]


if __name__ == "__main__":
    main()
