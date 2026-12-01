"""Discover rocx-render across workspaces before and after #69."""

import json
from pathlib import Path
import subprocess


def renderer_present(metadata):
    directory = Path(metadata["workspace_root"]) / "crates/rocx-render"
    manifest = directory / "Cargo.toml"
    matches = [
        package for package in metadata["packages"]
        if package["name"] == "rocx-render" or Path(package["manifest_path"]) == manifest
    ]
    if matches:
        if len(matches) == 1:
            package = matches[0]
            if (package["name"] == "rocx-render" and Path(package["manifest_path"]) == manifest
                    and package["id"] in metadata["workspace_members"] and manifest.is_file()):
                return True
        raise ValueError("expected rocx-render as a workspace member at crates/rocx-render/Cargo.toml")
    if directory.exists() or directory.is_symlink():
        raise ValueError("crates/rocx-render exists but Cargo did not report the workspace member")
    return False


def main():
    # Check Cargo's exit status before considering absence. A broken workspace
    # (including an invalid/missing declared member) is not an optional absence.
    metadata = subprocess.check_output([
        "cargo", "metadata", "--locked", "--no-deps", "--format-version", "1",
        "--manifest-path", "Cargo.toml",
    ])
    print("present" if renderer_present(json.loads(metadata)) else "absent")


if __name__ == "__main__":
    main()
