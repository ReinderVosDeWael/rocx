"""Shared inputs for installed Python consumer checks."""

from pathlib import Path
import subprocess
import sys

import pytest

ROOT = Path(__file__).resolve().parents[2]


@pytest.fixture(scope="session")
def python_authoring_catalog(tmp_path_factory):
    """Run the independent Python authoring example once; readers do not edit it."""
    output = tmp_path_factory.mktemp("catalogs") / "all_features-python.docx"
    subprocess.run([sys.executable, ROOT / "examples/all_features.py", output], cwd=ROOT, check=True)
    return output
