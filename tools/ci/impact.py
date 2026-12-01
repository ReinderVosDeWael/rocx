"""Select Forgejo PR verification suites. Run the version from the PR base."""

import json
import os
import re
import subprocess
from pathlib import Path


SUITES = frozenset({
    "core_rust", "layout_rust", "renderer_rust", "core_python", "layout_python",
    "packed_js", "layout_wasm", "layout_ui", "mcp", "docs",
})
LAYOUT = frozenset({"layout_rust", "layout_python", "renderer_rust", "layout_wasm"})
WASM_UI = frozenset({"layout_wasm", "layout_ui"})
DOCS_AND_PYTHON = frozenset({"docs", "core_python"})
CORE_CRATE = "crates/rocx-core/"


def classify(path):
    """Return an audit label and direct plus downstream qualification."""
    # The core crate moved, but its Rust examples, native tests and shared
    # fixtures keep their consumers. Also handle the old side of a move.
    if path.startswith(CORE_CRATE):
        relative = path.removeprefix(CORE_CRATE)
        if relative in {"Cargo.toml", "LICENSE"} or relative.startswith(
            ("src/", "assets/", "examples/", "tests/")
        ):
            path = relative
        else:
            return "unknown core crate path", SUITES
    if path in {
        "Cargo.toml", "Cargo.lock", "pyproject.toml", "uv.lock", ".python-version",
        ".nvmrc", ".pre-commit-config.yaml",
    } or path.startswith((".forgejo/", ".github/", ".cargo/", "tools/ci/",
                          "tests/fixtures/", "tests/support/", "examples/showcase/")):
        return "shared input", SUITES
    if path.endswith(".json") and any(part in {"tests", "examples"} for part in path.split("/")[:-1]):
        return "test/catalog metadata", SUITES
    if path.startswith("crates/rocx-layout/python/") or path in {
        "crates/rocx-layout/pyproject.toml", "crates/rocx-layout/tests/python_consumer.py",
    }:
        return "layout Python host", frozenset({"layout_rust", "layout_python"})
    if path.startswith("crates/rocx-layout/"):
        return "layout geometry and downstream renderer and hosts", LAYOUT
    if path.startswith("crates/rocx-render/"):
        return "SVG renderer and experimental Wasm/UI consumers", WASM_UI | {"renderer_rust"}
    if path.startswith("javascript/experimental-layout/") or path == "tools/serve_layout_demo.py":
        return "experimental Wasm renderer and UI", WASM_UI
    if path.startswith(("src/", "assets/")) or path in {"README.md", "LICENSE"}:
        return "core and downstream hosts", SUITES - {"layout_ui"}
    if path.startswith(("crates/rocx-mcp/", "tests/mcp/", "tests/mcp_parity/")) or path in {
        "tools/check_mcp_parity.py", "tools/mcp_parity_surface.py",
    }:
        return "MCP native, inventory and installed stdio", frozenset({"mcp"})
    if path.startswith("python/"):
        return "Python host and installed consumers of it", DOCS_AND_PYTHON | {"packed_js"}
    if path == "tests/python_bindings/test_docs.py":
        return "documentation and Python assertions", DOCS_AND_PYTHON
    if path.startswith("tests/python_bindings/") or path == "tools/check_wheel.py":
        return "core Python qualification", frozenset({"core_python"})
    if path in {"javascript/README.md", "javascript/types/inspection.d.ts"}:
        return "packed JS, docs and Python assertions", DOCS_AND_PYTHON | {"packed_js"}
    if path == "javascript/tests/parity/editor.py":
        return "shared JS/Python editor oracle", frozenset({"packed_js", "core_python"})
    if path.startswith("javascript/types/") or (path.startswith("javascript/") and path.endswith(".d.ts")):
        return "published JS types", frozenset({"packed_js", "docs"})
    if path.startswith("examples/javascript/"):
        return "JS examples and embedded snippets", DOCS_AND_PYTHON | {"packed_js"}
    if path.startswith("javascript/") or path == "tools/check_javascript.py":
        return "packed JS editor host", frozenset({"packed_js"})
    if path.startswith(("examples/", "tests/javascript_parity/")):
        return "shared examples and oracles", SUITES
    if path in {"tests/authoring_builders.rs", "tests/run_format_builders.rs"}:
        return "native tests and catalog coverage assertions", DOCS_AND_PYTHON | {"core_rust", "packed_js"}
    if path.startswith("tests/python_docx/") or re.fullmatch(r"tests/[^/]+\.rs", path):
        return "native core tests", frozenset({"core_rust"})
    if path == "docs/EDITOR-RESOURCES.md":
        return "editor defaults inventory guide", DOCS_AND_PYTHON | {"packed_js"}
    if path in {"COMPATIBILITY.md", "docs/website/api/javascript.md", "tools/build_docs.py"}:
        return "documentation and Python assertions", DOCS_AND_PYTHON
    if path.startswith("docs/website/") or re.fullmatch(r"docs/[^/]+\.md", path) or path in {
        "mkdocs.yml", "AGENTS.md", "CHANGELOG.md", "CONTRIBUTING.md", "PYTHON_BINDINGS.md",
    }:
        return "documentation", frozenset({"docs"})
    return "unknown path", SUITES


def git(*args):
    return subprocess.check_output(["git", *args], stderr=subprocess.PIPE)


def changed_paths(base, head):
    """Use both PR paths and any additional integration changes on a verified merge."""
    for revision in (base, head):
        if not re.fullmatch(r"[0-9a-f]{40}", revision):
            raise ValueError("missing or invalid event base/head commit ID")
        if git("cat-file", "-t", revision).strip() != b"commit":
            raise ValueError("event base/head does not name a commit")
    if git("rev-parse", "--is-shallow-repository").strip() != b"false":
        raise ValueError("checkout history is shallow or unknown")
    merge_bases = git("merge-base", "--all", base, head).split()
    if len(merge_bases) != 1:
        raise ValueError("expected exactly one merge base")
    checkout, *parents = git("rev-list", "--parents", "-n", "1", "HEAD").decode("ascii").split()
    comparisons = [(merge_bases[0].decode("ascii"), head)]
    if checkout != head:
        if len(parents) != 2 or set(parents) != {base, head}:
            raise ValueError("checkout is neither the event head nor a merge of the event commits")
        comparisons.append((base, checkout))

    paths = set()
    for start, end in comparisons:
        # No rename detection: a move is deletion plus addition, so both old
        # and new ownership are counted. -z also handles whitespace and newlines.
        diff = git("diff", "--no-renames", "--no-ext-diff", "--no-textconv", "--name-only",
                   "-z", start, end, "--")
        if diff:
            if not diff.endswith(b"\0") or b"\0\0" in diff:
                raise ValueError("malformed NUL-terminated path list")
            paths.update(diff[:-1].decode("utf-8").split("\0"))
    if not paths:
        raise ValueError("empty PR diff")
    return paths, comparisons


def select(base, head):
    try:
        paths, comparisons = changed_paths(base, head)
    except subprocess.CalledProcessError as error:
        return SUITES, [f"Full verification: Git {error.cmd[1]} failed (exit {error.returncode})."]
    except (OSError, ValueError) as error:
        return SUITES, [f"Full verification: {error}."]

    audit = [f"Diff {start}..{end}" for start, end in comparisons]
    selected = set()
    for path in sorted(paths):
        label, suites = classify(path)
        selected.update(suites)
        audit.append(f"{json.dumps(path)}: {label} -> {', '.join(sorted(suites))}")
    return selected, audit


def main():
    selected, audit = select(os.environ.get("PR_BASE", ""), os.environ.get("PR_HEAD", ""))
    print("\n".join([*audit, "Selected suites: " + ", ".join(sorted(selected))]), flush=True)
    with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
        output.write("".join(f"{suite}={str(suite in selected).lower()}\n" for suite in sorted(SUITES)))


if __name__ == "__main__":
    main()
