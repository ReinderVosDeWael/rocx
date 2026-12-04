"""Measure Writer's periodic left stops against equivalent explicit stops."""

import os
from pathlib import Path
import subprocess
import tempfile
from xml.etree import ElementTree as ET

from generate_default_tabs import PITCHES

FIXTURES = Path(__file__).parent.resolve()


def boxes(pdf):
    tree = ET.fromstring(subprocess.check_output(["pdftotext", "-bbox", pdf, "-"]))
    words = [node for node in tree.iter() if node.tag.rsplit("}", 1)[-1] == "word"]
    assert [n.text for n in words] == ["A", "B", "C", "MMMM", "D", "After"]
    assert len({node.get("yMin") for node in words[:3]}) == 1
    assert words[3].get("yMin") == words[4].get("yMin") != words[0].get("yMin")
    x = [float(node.get("xMin")) for node in words]
    return tuple(round(delta, 2) for delta in [x[1] - x[0], x[2] - x[0], x[4] - x[3]])


if __name__ == "__main__":
    print(subprocess.check_output(["libreoffice", "--version"], text=True).strip())
    with tempfile.TemporaryDirectory(prefix="rocx-tab-probe-", dir=os.environ.get("TMPDIR")) as tmp:
        output = Path(tmp).resolve()
        inputs = sorted(FIXTURES.glob("physical-default-tabs-*.docx"))
        subprocess.run([
            "libreoffice", f"-env:UserInstallation={(output / 'profile').as_uri()}",
            "--headless", "--convert-to", "pdf", "--outdir", str(output), *inputs,
        ], check=True, stdout=subprocess.DEVNULL, env={**os.environ, "LC_ALL": "C.UTF-8"})
        for pitch in PITCHES:
            periodic = boxes(output / f"physical-default-tabs-{pitch}.pdf")
            explicit = boxes(output / f"physical-default-tabs-{pitch}-explicit.pdf")
            assert periodic == explicit
            print(f"{pitch} twips: B, C, D from row origin = {periodic} pt (periodic and explicit)")
