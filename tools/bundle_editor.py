"""Package the editor client and service, without the LanguageTool runtime."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile


ROOT = Path(__file__).resolve().parents[1]
NATIVE_TOOLS = ("run-editor-stack.mjs", "serve-editor-services.mjs", "editor-services.mjs")


def build_native(root):
    command = [
        "cargo", "build", "--locked", "--release", "-p", "rocx-web", "--bin", "rocx-web",
        "--message-format=json-render-diagnostics",
    ]
    executable = None
    with subprocess.Popen(command, cwd=root, stdout=subprocess.PIPE, text=True) as process:
        for line in process.stdout:
            message = json.loads(line)
            if message["reason"] == "compiler-artifact" and message.get("executable"):
                executable = Path(message["executable"])
            elif message["reason"] == "compiler-message" and message["message"].get("rendered"):
                print(message["message"]["rendered"], file=sys.stderr, end="")
        if process.wait() != 0 or executable is None:
            raise ValueError("could not build rocx-web")
    return executable


def bundle(root, output, native_binary=None):
    dist = root / "javascript/editor-demo/dist"
    if not (dist / "index.html").is_file():
        raise ValueError("build the Svelte editor first (or run just bundle-editor)")
    tools = root / "tools"
    if native_binary is None:
        modules = [tools / name for name in ("serve_editor_demo.py", "editor_rewrite.py", "language_client.py")]
        runtime = [(path, f"tools/{path.name}") for path in [*modules, *sorted(tools.glob("webapp_*.py"))]]
        readme = root / "docs/EDITOR-BUNDLE.md"
    else:
        if not os.access(native_binary, os.X_OK):
            raise ValueError("the native rocx-web binary must be executable")
        runtime = [
            (native_binary, "bin/rocx-web"),
            (tools / "launch-native-editor.sh", "start-editor"),
            *((tools / name, f"tools/{name}") for name in NATIVE_TOOLS),
        ]
        readme = root / "docs/NATIVE-EDITOR-BUNDLE.md"

    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        payload = Path(tmp) / "editor.tar"
        with tarfile.open(payload, "w") as package:
            def add(path, name, *, executable=False):
                if path.is_symlink() or not path.is_file():
                    raise ValueError(f"bundle input must be a regular file: {path}")

                def metadata(info):
                    info.mode = 0o755 if executable else 0o644
                    info.uid = info.gid = 0
                    info.uname = info.gname = ""
                    return info

                package.add(path, f"rocx-editor/{name}", filter=metadata)

            for path in sorted(dist.rglob("*")):
                if path.is_symlink():
                    raise ValueError(f"bundle asset cannot be a symlink: {path}")
                if path.is_file():
                    add(path, path.relative_to(root).as_posix())
            for path, name in runtime:
                add(path, name, executable=name in {"bin/rocx-web", "start-editor"})
            add(root / "LICENSE", "LICENSE")
            add(readme, "README.md")
            for name in ("POSTGRES-LIBRARY.md", "POSTGRES19-QUALIFICATION.md", "LIBRARY-MIGRATION.md"):
                add(root / "docs" / name, name)
        os.replace(payload, output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    native = parser.add_mutually_exclusive_group()
    native.add_argument("--native-binary", type=Path, help="package an already-built rocx-web executable")
    native.add_argument("--build-native", action="store_true", help="build and package rocx-web")
    args = parser.parse_args()
    output = args.output.absolute()
    try:
        binary = build_native(ROOT) if args.build_native else args.native_binary
        bundle(ROOT, output, binary)
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    print(output)


if __name__ == "__main__":
    main()
