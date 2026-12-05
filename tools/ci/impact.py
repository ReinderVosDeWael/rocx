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
PACKAGING_AND_DOCS = DOCS_AND_PYTHON | {"packed_js"}
CORE_CRATE = "crates/rocx-core/"
REGULAR_MODES = {"100644", "100755"}
LAYOUT_FONTS = "crates/rocx-layout/tests/fonts/"
STAGED_LAYOUT_FONTS = frozenset({
    LAYOUT_FONTS + name
    for name in ("DejaVuSans-subset.ttf", "NotoSans-subset.ttf", "LICENSE.txt", "LICENSE-NotoSans.txt")
})

# Only reviewed inputs to the separate Web editor workflow. Do not infer
# ownership of new source files from their names.
WEB_EDITOR_TOOLS = frozenset({
    "bundle_editor", "check_editor_browser", "check_editor_bundle",
    "editor_rewrite", "language_client", "languagetool_runtime", "pg_test_library",
    "run_editor_stack", "serve_editor_demo", "smoke_core_review", "smoke_direct_write",
    "smoke_editor_demo", "smoke_format_editor", "smoke_language_editor",
    "smoke_library_conflict", "smoke_library_editor", "smoke_paragraph_editor",
    "smoke_rewrite_demo", "smoke_text_editing_tools", "smoke_workspace_tools",
    "webapp_core_edits", "webapp_formatting", "webapp_history", "webapp_insert_tools",
    "webapp_library", "webapp_list_tools", "webapp_object_tools", "webapp_paragraph_format",
    "webapp_review_tools", "webapp_text_tools", "webapp_toolbar", "webapp_tracked_edits",
})
WEB_EDITOR_TESTS = frozenset({
    "test_editor_demo", "test_editor_rewrite", "test_editor_stack",
    "test_import_legacy_library", "test_language_client", "test_language_http",
    "test_languagetool_runtime", "test_webapp_core_edits", "test_webapp_core_http",
    "test_webapp_direct_write", "test_webapp_format_routes", "test_webapp_formatting",
    "test_webapp_history", "test_webapp_insert_tools", "test_webapp_library",
    "test_webapp_library_http", "test_webapp_list_tools", "test_webapp_object_tools",
    "test_webapp_paragraph_format", "test_webapp_review_tools", "test_webapp_text_tools",
    "test_webapp_tracked_edits",
})
WEB_EDITOR_FRONTEND = frozenset({
    "App.svelte", "InsertTools.svelte", "ListTools.svelte", "MoreDocumentTools.svelte",
    "ObjectTools.svelte", "ParagraphOptions.svelte", "PreserveReview.svelte", "Proofread.svelte",
    "ReviewTools.svelte", "RevisionHistory.svelte", "SavedDocuments.svelte", "TextEditingTools.svelte",
    "TextTools.svelte", "WorkspaceTools.svelte", "editor.css", "editor.mjs", "index.html",
    "proofread.mjs", "proofread.test.mjs", "workspace-tools.css",
    # These build inputs are local to the Svelte app, not the published JS package.
    "package.json", "package-lock.json", "vite.config.js",
})
WEB_EDITOR_PATHS = frozenset(
    [f"tools/{name}.py" for name in WEB_EDITOR_TOOLS]
    + [f"tools/tests/{name}.py" for name in WEB_EDITOR_TESTS]
    + [f"javascript/editor-demo/{name}" for name in WEB_EDITOR_FRONTEND]
) | frozenset({
    "tools/migrations/import_legacy_library.py",
    # Included in the editor bundle, not in the public documentation build.
    "docs/EDITOR-BUNDLE.md", "docs/LIBRARY-MIGRATION.md",
    "docs/POSTGRES-LIBRARY.md", "docs/POSTGRES19-QUALIFICATION.md",
})

# Core examples are potential docs snippets; several are executed for package
# parity as well. Keep the shared catalog and its metadata on the full route.
CORE_RUST_EXAMPLES = frozenset({
    "async_text.rs", "branded_report.rs", "branded_report_data.tsv", "conditional.rs",
    "feature_parity.rs", "fields.rs", "hyperlinks.rs", "image_dependencies.rs",
    "javascript_editor_oracle.rs", "javascript_parity_oracles.rs", "javascript_workflow.rs",
    "notes.rs", "plain.rs", "property_dependencies.rs", "ranges.rs", "resolution_options.rs",
    "reviewed_replacement.rs", "text_runs.rs",
})
CORE_PYTHON_EXAMPLES = frozenset({
    "branded_report.py", "branded_report_template.py", "fields.py", "hyperlinks.py",
    "image_dependencies.py", "javascript_workflow.py", "notes.py", "plain.py",
    "property_dependencies.py", "ranges.py", "resolution_options.py", "test_branded_report.py",
})


def classify(path, *, content_only=False):
    """Include packed provenance for shipped core files and structural tool changes."""
    label, suites = owners(path)
    if path.startswith(CORE_CRATE):
        return f"{label}; shipped npm source", suites | {"packed_js"}
    if path.startswith("tools/") and not content_only:
        # Frozen test inputs include all tools/. Only audited content edits can
        # skip packed JS: these bytes are compared to this checkout's own
        # snapshot, not to a fixed version. Add/delete/mode changes still run it.
        return f"{label}; structural change to packed test inputs", suites | {"packed_js"}
    return label, suites


def owners(path):
    """Return an audit label and direct plus downstream qualification."""
    # The core crate moved, but its Rust examples, native tests and shared
    # fixtures keep their consumers. Also handle the old side of a move.
    in_core_crate = path.startswith(CORE_CRATE)
    if in_core_crate:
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
    if path == "crates/rocx-layout/examples/font_atlas.rs":
        return "layout and Firefox demo font atlas", LAYOUT | WASM_UI
    if path in STAGED_LAYOUT_FONTS:
        return "layout and Firefox demo staged fonts or licenses", LAYOUT | WASM_UI
    if path.startswith("crates/rocx-layout/tests/fixtures/") and path.endswith(".docx"):
        # The demo stages a subset of this corpus. Cover additions to its
        # staging list without maintaining a second inventory here.
        return "layout DOCX fixtures and Firefox demo staging", LAYOUT | WASM_UI
    if path.startswith("crates/rocx-layout/"):
        return "layout geometry and downstream renderer and hosts", LAYOUT
    if path.startswith("crates/rocx-render/") or path == "tools/check_renderer_consumer.py":
        return "SVG renderer and experimental Wasm/UI consumers", WASM_UI | {"renderer_rust"}
    if path in {"tools/tests/test_serve_layout_demo.py", "tools/tests/serve_layout_demo.test.mjs"}:
        return "layout staging tests run in Wasm parity before Firefox", frozenset({"layout_wasm"})
    if path.startswith("javascript/experimental-layout/") or path in {
        "tools/serve_layout_demo.py", "tools/serve_layout_demo.mjs", "tools/smoke_layout_demo.mjs",
    }:
        return "experimental Wasm renderer and UI", WASM_UI
    if path.startswith("javascript/src/"):
        return "published JS and shared experimental Wasm adapter", WASM_UI | {"packed_js"}
    if path == "README.md":
        return "Rust/Python package readme and packed JS source input", PACKAGING_AND_DOCS
    if path == "justfile":
        return "local editor and layout launchers; separate Web editor workflow", WASM_UI
    if path in WEB_EDITOR_PATHS:
        return "separate Web editor workflow", frozenset()
    if path.startswith("javascript/editor-demo/"):
        return "unknown Web editor path", SUITES
    if path == "src/editor/layout_bridge.rs" or path.startswith("src/editor/layout_bridge/"):
        # Only rocx-layout enables this hidden feature in downstream builds.
        # Core's all-features tests and Rustdoc still compile it.
        return "feature-gated core layout bridge", LAYOUT | {"core_rust", "docs", "packed_js"}
    if path.startswith(("src/", "assets/")) or path == "LICENSE":
        return "core and downstream hosts", SUITES - {"layout_ui"}
    if path.startswith(("crates/rocx-mcp/", "tests/mcp/", "tests/mcp_parity/")) or path in {
        "tools/check_mcp_parity.py", "tools/mcp_parity_surface.py",
    }:
        return "MCP native, inventory and installed stdio", frozenset({"mcp"})
    if path.startswith("python/"):
        return "Python host and installed consumers of it", PACKAGING_AND_DOCS
    if path == "tests/python_bindings/test_docs.py":
        return "documentation and Python assertions", DOCS_AND_PYTHON
    if path.startswith("tests/python_bindings/") or path == "tools/check_wheel.py":
        return "core Python qualification", frozenset({"core_python"})
    if path in {"javascript/README.md", "javascript/types/inspection.d.ts"}:
        return "packed JS, docs and Python assertions", PACKAGING_AND_DOCS
    if path == "javascript/tests/parity/editor.py":
        return "shared JS/Python editor oracle", frozenset({"packed_js", "core_python"})
    if path.startswith("javascript/types/") or (path.startswith("javascript/") and path.endswith(".d.ts")):
        return "published JS types", frozenset({"packed_js", "docs"})
    if path.startswith("examples/javascript/"):
        return "JS examples and embedded snippets", PACKAGING_AND_DOCS
    if path.startswith("javascript/") or path in {
        "tools/check_javascript.py", "tools/tests/test_catalog_validation.py",
    }:
        return "packed JS editor host", frozenset({"packed_js"})
    if path.startswith("examples/"):
        example = path.removeprefix("examples/")
        if example in CORE_RUST_EXAMPLES:
            return "core Rust examples, docs and package parity", PACKAGING_AND_DOCS | {"core_rust"}
        if not in_core_crate and example in CORE_PYTHON_EXAMPLES:
            return "core Python examples, docs and package parity", PACKAGING_AND_DOCS
    if path.startswith(("examples/", "tests/javascript_parity/")):
        return "shared examples and oracles", SUITES
    if path in {"tests/authoring_builders.rs", "tests/run_format_builders.rs"}:
        return "native tests and catalog coverage assertions", DOCS_AND_PYTHON | {"core_rust", "packed_js"}
    if path.startswith("tests/python_docx/") or re.fullmatch(r"tests/[^/]+\.rs", path):
        return "native core tests", frozenset({"core_rust"})
    if path == "docs/EDITOR-RESOURCES.md":
        return "editor defaults inventory guide", PACKAGING_AND_DOCS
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

    changes = {}
    for start, end in comparisons:
        # No rename detection: a move is deletion plus addition, so both old
        # and new ownership are counted. Raw records also expose symlink modes.
        diff = git("diff", "--no-renames", "--no-ext-diff", "--no-textconv", "--raw",
                   "--no-abbrev", "-z", start, end, "--")
        if not diff:
            continue
        fields = diff.decode("utf-8").split("\0")
        if fields.pop() != "" or len(fields) % 2 or not all(fields):
            raise ValueError("malformed NUL-terminated raw diff")
        for header, path in zip(fields[::2], fields[1::2], strict=True):
            entry = re.fullmatch(r":([0-7]{6}) ([0-7]{6}) [0-9a-f]{40} [0-9a-f]{40} ([ADMT])", header)
            if not entry:
                raise ValueError("unexpected raw diff record")
            old_mode, new_mode, status = entry.groups()
            if (old_mode == "000000") != (status == "A") or (new_mode == "000000") != (status == "D"):
                raise ValueError("inconsistent modes in raw diff record")
            changes.setdefault(path, set()).add((old_mode, new_mode, status))
    if not changes:
        raise ValueError("empty PR diff")
    return changes, comparisons


def select(base, head):
    try:
        changes, comparisons = changed_paths(base, head)
    except subprocess.CalledProcessError as error:
        return SUITES, [f"Full verification: Git {error.cmd[1]} failed (exit {error.returncode})."]
    except (OSError, ValueError) as error:
        return SUITES, [f"Full verification: {error}."]

    audit = [f"Diff {start}..{end}" for start, end in comparisons]
    selected = set()
    for path, entries in sorted(changes.items()):
        content_only = all(status == "M" and old == new and old in REGULAR_MODES
                           for old, new, status in entries)
        label, suites = classify(path, content_only=content_only)
        if any({old, new} - REGULAR_MODES - {"000000"} for old, new, _ in entries):
            label, suites = "non-regular file in diff", SUITES
        selected.update(suites)
        statuses = ", ".join(f"{status} {old}/{new}" for old, new, status in sorted(entries))
        audit.append(f"{json.dumps(path)}: {label} [{statuses}] -> {', '.join(sorted(suites)) or 'none'}")
    return selected, audit


def main():
    selected, audit = select(os.environ.get("PR_BASE", ""), os.environ.get("PR_HEAD", ""))
    print("\n".join([*audit, "Selected suites: " + (", ".join(sorted(selected)) or "none")]), flush=True)
    with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
        output.write("".join(f"{suite}={str(suite in selected).lower()}\n" for suite in sorted(SUITES)))


if __name__ == "__main__":
    main()
