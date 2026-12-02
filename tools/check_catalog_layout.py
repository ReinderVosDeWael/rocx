"""Check three-binding authored package identity and cold layout admission."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

from check_examples import CATALOG_SUFFIXES, ROOT, exact_bytes


BASELINE = ROOT / "crates/rocx-layout/tests/catalog-admission.json"
FONT = ROOT / "crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf"
WASM_PROBE = ROOT / "javascript/experimental-layout/catalog-admission.mjs"
PREFIXES = {host: f"all_features-{host}" for host in ("rust", "python", "javascript")}


def inventory(directory, host):
    prefix = PREFIXES[host]
    paths = {path.name: path for path in directory.glob(f"{prefix}*.docx")}
    expected = {f"{prefix}{suffix}" for suffix in CATALOG_SUFFIXES}
    if paths.keys() != expected:
        raise ValueError(
            f"{host} catalog inventory: missing {sorted(expected - paths.keys())}, "
            f"unexpected {sorted(paths.keys() - expected)}"
        )
    for path in paths.values():
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"{host} catalog artifact is not a regular file: {path}")
    return {suffix: paths[prefix + suffix].resolve() for suffix in CATALOG_SUFFIXES}


def identities(packages):
    hashes = {}
    for suffix, path in packages["rust"].items():
        native = path.read_bytes()
        for host in ("python", "javascript"):
            try:
                hashes[suffix] = exact_bytes(native, packages[host][suffix].read_bytes(), language=host)
            except AssertionError as error:
                raise ValueError(f"{suffix}: {error}") from error
    return hashes


def probe_python(font, paths):
    from rocx_layout import LayoutSession

    results = []
    for path in paths:
        session = LayoutSession(font, 768)
        data = path.read_bytes()
        try:
            opened = session.open_sized_section_pages(data)
        except ValueError as error:
            result = {"status": "rejected", "diagnostic": str(error)}
        else:
            result = {"status": "supported", "pages": opened.geometry().page_count}
        results.append({"artifact": str(path), **result})
    return results


def probe_command(*args):
    return json.loads(subprocess.check_output(args, text=True))


def reconcile(packages, reports, expected):
    if expected.keys() != packages["rust"].keys():
        raise ValueError("catalog admission baseline must cover exactly the catalog inventory")
    if reports.keys() != packages.keys():
        raise ValueError("catalog admission requires all three host reports")
    for host, rows in reports.items():
        # Check identities and ordering before joining by suffix. In particular,
        # a duplicate or truncated report must never pass an all()/zip() check.
        if (not isinstance(rows, list) or not all(isinstance(row, dict) for row in rows)
                or [row.get("artifact") for row in rows] != [str(path) for path in packages[host].values()]):
            raise ValueError(f"{host}: admission rows do not match the complete ordered input inventory")
        for (suffix, _), row in zip(packages[host].items(), rows, strict=True):
            result = {key: value for key, value in row.items() if key != "artifact"}
            if result != expected[suffix]:
                raise ValueError(f"{host} {suffix}: expected {expected[suffix]!r}, got {result!r}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("native_dir", type=Path, help="Rust and Python catalog outputs")
    parser.add_argument("javascript_dir", type=Path, help="Node catalog outputs")
    parser.add_argument("native_probe", type=Path, help="compiled catalog_admission example")
    parser.add_argument("wasm_glue", type=Path, help="experimental layout rocx.js from wasm-bindgen")
    parser.add_argument("--require-supported", action="store_true", help="fail if any input is rejected")
    args = parser.parse_args()

    try:
        packages = {
            host: inventory(args.javascript_dir if host == "javascript" else args.native_dir, host)
            for host in PREFIXES
        }
        hashes = identities(packages)
        font = FONT.read_bytes()
        reports = {
            "rust": probe_command(args.native_probe.resolve(), FONT, *packages["rust"].values()),
            "python": probe_python(font, packages["python"].values()),
            "javascript": probe_command(
                "node", WASM_PROBE, args.wasm_glue.resolve(), FONT, *packages["javascript"].values()
            ),
        }
        expected = json.loads(BASELINE.read_text(encoding="utf-8"))
        reconcile(packages, reports, expected)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"catalog layout audit: {error}\n")

    supported = sum(row["status"] == "supported" for row in expected.values())
    report = {
        "package_identity": {
            "hosts": list(packages),
            "sha256": hashes,
        },
        "cold_admission": {
            "hosts": ["native Rust", "installed Python", "experimental Wasm in Node"],
            "font_sha256": hashlib.sha256(font).hexdigest(),
            "font_size_64th_pt": 768,
            "results": expected,
            "supported": supported,
            "rejected": len(expected) - supported,
        },
        "layout_qualification": {
            "status": "not_run",
            "checks": ["geometry", "hits", "selection", "warm/cold reflow", "export"],
        },
    }
    json.dump(report, sys.stdout, indent=2)
    print()
    return int(args.require_supported and supported != len(expected))


if __name__ == "__main__":
    sys.exit(main())
