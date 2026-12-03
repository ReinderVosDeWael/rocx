"""Measure Writer decimal-tab separator origins under dot and comma locales."""
import argparse
from collections import defaultdict
import json
import os
from pathlib import Path
import subprocess
import tempfile
import xml.etree.ElementTree as ET

from docx.enum.text import WD_TAB_ALIGNMENT

from generate_decimal_tabs import TEXT, verify, generate


def observe(output, cases, locale):
    output.mkdir()
    env = {**os.environ, "LC_ALL": locale}
    decimal = subprocess.check_output(
        ["locale", "decimal_point"], env=env, text=True, stderr=subprocess.STDOUT,
    ).strip()
    if decimal not in (".", ","):
        raise ValueError(f"{locale}: expected a dot or comma decimal locale, got {decimal!r}")

    for name, data in cases.items():
        (output / f"{name}.docx").write_bytes(data)
    subprocess.run(
        [
            "libreoffice", f"-env:UserInstallation={(output / 'profile').as_uri()}",
            "--headless", "--convert-to", "pdf", "--outdir", str(output),
            *(str(output / f"{name}.docx") for name in cases),
        ],
        env=env, check=True, timeout=60, stdout=subprocess.DEVNULL,
    )
    positions = {}
    for name in cases:
        pdf = output / f"{name}.pdf"
        svg = output / f"{name}.svg"
        text = subprocess.check_output(["pdftotext", "-layout", str(pdf), "-"], text=True)
        fields = [line.split() for line in text.split("\f", 1)[0].splitlines() if line.strip()]
        punctuation = "," if name == "matched-comma" else "."
        if fields != [["A", f"12{punctuation}3"], ["B", f"4{punctuation}56"]]:
            raise ValueError(f"{locale}/{name}: unexpected extracted rows: {fields!r}")
        subprocess.run(["pdftocairo", "-f", "1", "-l", "1", "-svg", str(pdf), str(svg)], check=True)
        rows = defaultdict(list)
        for use in ET.parse(svg).iter("{http://www.w3.org/2000/svg}use"):
            rows[float(use.attrib["y"])].append(float(use.attrib["x"]))
        ordered = [origins for _, origins in sorted(rows.items())]
        if [len(origins) for origins in ordered] != [5, 5]:
            raise ValueError(f"{locale}/{name}: cannot identify separator glyphs in {ordered!r}")
        positions[name] = [round(ordered[0][3], 3), round(ordered[1][2], 3)]
    return {"locale_decimal": decimal, "separator_origins_pt": positions}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("locales", nargs="*", default=["C.UTF-8", "en_DK.utf8"])
    args = parser.parse_args()
    fixtures = verify()
    cases = {
        "right-control": fixtures[""],
        "dot-setting": fixtures["-decimal"],
        "comma-setting-dot-field": fixtures["-comma"],
        "matched-comma": generate(WD_TAB_ALIGNMENT.DECIMAL, ",", TEXT.replace(".", ",")),
    }
    preferred = Path("/tmp/opencode")
    with tempfile.TemporaryDirectory(
        prefix="rocx-decimal-writer-", dir=preferred if preferred.is_dir() else None,
    ) as tmp:
        result = {
            locale: observe(Path(tmp).resolve() / str(index), cases, locale)
            for index, locale in enumerate(args.locales)
        }
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
