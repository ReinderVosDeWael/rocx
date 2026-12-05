"""Package the editor client and service, without the LanguageTool runtime."""

import argparse
import os
from pathlib import Path
import tarfile
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    dist = ROOT / "javascript/editor-demo/dist"
    if not (dist / "index.html").is_file():
        parser.error("build the Svelte editor first (or run just bundle-editor)")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        scratch = Path(tmp)
        payload = scratch / "editor.tar"
        with tarfile.open(payload, "w") as package:
            for path in sorted(dist.rglob("*")):
                if path.is_file():
                    package.add(path, "rocx-editor/" + path.relative_to(ROOT).as_posix())
            tools = ROOT / "tools"
            modules = [tools / name for name in ("serve_editor_demo.py", "editor_rewrite.py", "language_client.py")]
            for path in [*modules, *sorted(tools.glob("webapp_*.py"))]:
                package.add(path, f"rocx-editor/tools/{path.name}")
            package.add(ROOT / "LICENSE", "rocx-editor/LICENSE")
            package.add(ROOT / "docs/EDITOR-BUNDLE.md", "rocx-editor/README.md")
            for name in ("POSTGRES-LIBRARY.md", "POSTGRES19-QUALIFICATION.md", "LIBRARY-MIGRATION.md"):
                package.add(ROOT / "docs" / name, f"rocx-editor/{name}")
        os.replace(payload, output)
    print(output)


if __name__ == "__main__":
    main()
