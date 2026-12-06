"""Select Web editor checks; the workflow reads this file from the diff base."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import unittest


PREFIX = "javascript/editor-demo/"
SMOKES = (
    "editor_demo", "rewrite_demo", "workspace_tools", "text_editing_tools",
    "language_editor", "core_review", "format_editor", "paragraph_editor",
    "direct_write", "writer_toolbar", "library_editor", "library_conflict",
)
# The workspace and language witnesses exercise native editing even though
# the harness also enables them without --core.
NATIVE_SMOKES = set(SMOKES) - {"editor_demo", "rewrite_demo", "text_editing_tools"}
LIBRARY_SMOKES = {"library_editor", "library_conflict"}
REVISION_UI_SMOKES = ("core_review", "format_editor", "paragraph_editor", "direct_write")
DB_UNITS = {"browser_runner", "webapp_library", "webapp_library_http", "import_legacy_library"}
NATIVE_UNITS = {
    "webapp_core_edits", "webapp_core_http", "webapp_direct_write",
    "webapp_format_routes", "webapp_formatting", "webapp_history",
    "webapp_insert_tools", "webapp_library_http", "webapp_list_tools",
    "webapp_object_tools", "webapp_paragraph_format", "webapp_review_tools",
    "webapp_text_tools", "webapp_tracked_edits",
}


def checks(*, units=(), smokes=(), node=False):
    return set(units) | {f"smoke:{smoke}" for smoke in smokes} | ({"node"} if node else set())


LIBRARY = checks(units=("webapp_library", "webapp_library_http"), smokes=LIBRARY_SMOKES)
FRONTEND = {
    "proofread.test.mjs": checks(node=True),
    "proofread.mjs": checks(node=True, smokes=("language_editor",)),
    "Proofread.svelte": checks(smokes=("language_editor",)),
    "SavedDocuments.svelte": checks(smokes=LIBRARY_SMOKES),
    # Exercise the surrounding preserving UI across multiple revision-producing
    # actions. None of these journeys claims to interact with the history panel.
    "RevisionHistory.svelte": checks(smokes=REVISION_UI_SMOKES),
    "WorkspaceTools.svelte": checks(smokes=("workspace_tools", "writer_toolbar")),
    "WriterTabs.svelte": checks(smokes=SMOKES),
    "WriterGroup.svelte": checks(smokes=SMOKES),
    "WriterFileMenu.svelte": checks(smokes=SMOKES),
    "workspace-tools.css": checks(smokes=("workspace_tools", "writer_toolbar")),
    "TextEditingTools.svelte": checks(smokes=("text_editing_tools",)),
    "ParagraphOptions.svelte": checks(smokes=("paragraph_editor", "direct_write")),
}

BACKEND = {
    "tools/editor_rewrite.py": checks(
        units=("editor_rewrite",), smokes=("rewrite_demo", "core_review"),
    ),
    "tools/language_client.py": checks(
        units=("language_client", "language_http"), smokes=("language_editor",),
    ),
    "tools/webapp_library.py": LIBRARY | checks(units=("import_legacy_library",)),
    "tools/webapp_history.py": checks(units=("webapp_history", "webapp_format_routes")),
    "tools/migrations/import_legacy_library.py": checks(units=("import_legacy_library",)),
    "tools/webapp_formatting.py": checks(
        units=("webapp_formatting", "webapp_format_routes", "webapp_history", "webapp_text_tools"),
        smokes=("format_editor", "paragraph_editor"),
    ),
    "tools/webapp_paragraph_format.py": checks(
        units=("webapp_paragraph_format", "webapp_format_routes"),
        smokes=("paragraph_editor", "direct_write"),
    ),
    "tools/webapp_tracked_edits.py": checks(
        units=("webapp_tracked_edits", "webapp_review_tools", "webapp_core_edits", "webapp_format_routes"),
        smokes=("paragraph_editor",),
    ),
    **{
        f"tools/webapp_{tool}_tools.py": checks(units=(f"webapp_{tool}_tools", "webapp_format_routes"))
        for tool in ("insert", "list", "object", "review", "text")
    },
}

# Some test modules also provide fixtures to other collected tests.
UNIT_CONSUMERS = {
    "language_client": {"language_http"},
    "webapp_core_edits": {"webapp_history"},
    "webapp_core_http": {"webapp_direct_write", "webapp_format_routes", "webapp_history", "webapp_library_http"},
}
KNOWN_UNITS = NATIVE_UNITS | DB_UNITS | {
    "editor_demo", "editor_rewrite", "editor_stack", "language_client", "language_http",
    "languagetool_runtime",
}
PACKAGED_DOCS = {
    "docs/EDITOR-BUNDLE.md", "docs/POSTGRES-LIBRARY.md", "docs/POSTGRES19-QUALIFICATION.md",
    "docs/LIBRARY-MIGRATION.md",
}
SHARED = {
    "Cargo.toml", "Cargo.lock", "pyproject.toml", "uv.lock", ".python-version", ".nvmrc",
    "compose.yaml", "justfile", "LICENSE", "README.md",
    "tools/serve_editor_demo.py", "tools/run_editor_stack.py", "tools/languagetool_runtime.py",
    "tools/tests/test_languagetool_runtime.py",
    "tools/check_editor_browser.py", "tools/editor_test_process.py", "tools/pg_test_library.py",
    "tools/webapp_core_edits.py", "tools/webapp_toolbar.py",
    "tools/bundle_editor.py", "tools/check_editor_bundle.py",
}
# These are downstream of rocx-core, or separate browser/binding consumers.
# Do not exempt their Cargo manifests: workspace resolution is shared.
OTHER_PRODUCT_SOURCES = (
    "crates/rocx-layout/src/", "crates/rocx-mcp/src/", "crates/rocx-render/src/",
    "javascript/src/", "javascript/types/",
    "javascript/experimental-layout/src/", "javascript/experimental-layout/demo/",
)


def classify(path):
    """Return a rationale and checks; None means full, empty sets mean no-op."""
    if path in SHARED or path.startswith((
        ".forgejo/", ".github/", ".cargo/", "tools/ci/", "services/", "crates/rocx-core/", "python/",
    )):
        return "shared runtime, configuration or qualification input", None
    if path in PACKAGED_DOCS:
        return "documentation shipped in the editor bundle", {"bundle"}
    if path in BACKEND:
        # The offline importer isn't installed in the editor package.
        if path == "tools/migrations/import_legacy_library.py":
            return "offline importer", BACKEND[path]
        return "shipped backend dependency", BACKEND[path] | {"bundle"}
    if path.startswith(PREFIX) and path.removeprefix(PREFIX) in FRONTEND:
        name = path.removeprefix(PREFIX)
        if name == "proofread.test.mjs":
            return "frontend test only", FRONTEND[name]
        return "shipped frontend dependency", FRONTEND[name] | {"bundle"}
    match = re.fullmatch(r"tools/tests/test_(\w+)\.py", path)
    if match and (unit := match[1]) in KNOWN_UNITS:
        return "unit test change", {unit} | UNIT_CONSUMERS.get(unit, set())
    if path.startswith(OTHER_PRODUCT_SOURCES):
        return "separate product source", set()
    # Dependents of the browser fixture scripts are broad; any harness edit
    # (including adding a new script) must exercise normal full discovery.
    if (
        re.fullmatch(r"docs/(?:website/)?(?:[^/]+/)*[^/]+\.md", path)
        or path in {"AGENTS.md", "CHANGELOG.md", "CONTRIBUTING.md", "PYTHON_BINDINGS.md"}
    ):
        return "documentation outside the editor bundle", set()
    return "unknown or shared path", None


def git(*args):
    return subprocess.check_output(["git", *args], stderr=subprocess.PIPE)


def changes(base, head, event):
    """Verify the event range and include changes on an exact PR merge."""
    for revision in (base, head):
        if not re.fullmatch(r"[0-9a-f]{40}", revision):
            raise ValueError("missing or invalid event base/head commit ID")
        if git("cat-file", "-t", revision).strip() != b"commit":
            raise ValueError("event base/head does not name a commit")
    if git("rev-parse", "--is-shallow-repository").strip() != b"false":
        raise ValueError("checkout history is shallow or unknown")
    merge_bases = git("merge-base", "--all", base, head).decode("ascii").split()
    if len(merge_bases) != 1 or not re.fullmatch(r"[0-9a-f]{40}", merge_bases[0]):
        raise ValueError("expected exactly one merge base")
    checkout, *parents = git("rev-list", "--parents", "-n", "1", "HEAD").decode("ascii").split()
    comparisons = [(merge_bases[0], head)]
    if event == "push":
        if checkout != head or merge_bases[0] != base:
            raise ValueError("push checkout or ancestry cannot be verified")
    elif checkout != head:
        if len(parents) != 2 or set(parents) != {base, head}:
            raise ValueError("checkout is neither the event head nor a merge of the event commits")
        comparisons.append((base, checkout))
    paths = set()
    audit = []
    for start, end in comparisons:
        audit.append(f"Diff {start}..{end}")
        # With rename detection off, a rename includes a D and triggers full
        # qualification, even when both paths look independently harmless.
        raw = git("diff", "--no-renames", "--no-ext-diff", "--no-textconv", "--name-status", "-z",
                  start, end, "--")
        if not raw:
            continue
        fields = raw.decode("utf-8").split("\0")
        if fields.pop() != "" or len(fields) % 2 or not all(fields):
            raise ValueError("malformed NUL-terminated diff")
        for status, path in zip(fields[::2], fields[1::2]):
            if status not in {"A", "M"}:
                raise ValueError(f"non-add/modify diff ({status!r}) for {json.dumps(path)}")
            paths.add(path)
    if not paths:
        raise ValueError("empty PR diff")
    return paths, audit


def select(base, head, event="pull_request"):
    if event not in {"pull_request", "push"}:
        return None, [f"Full qualification: event {event!r} is not scoped."]
    try:
        paths, audit = changes(base, head, event)
    except subprocess.CalledProcessError as error:
        return None, [f"Full qualification: Git {error.cmd[1]} failed (exit {error.returncode})."]
    except (OSError, ValueError) as error:
        return None, [f"Full qualification: {error}."]

    selected = set()
    full = False
    for path in sorted(paths):
        label, plan = classify(path)
        audit.append(f"{json.dumps(path)}: {label}")
        if plan is None:
            full = True
        else:
            selected.update(plan)
    if event == "push" and selected:
        audit.append("Affected main push: retain full release qualification.")
        full = True
    return None if full else selected, audit


def outputs(selected):
    full = selected is None
    selected = selected or set()
    units = selected & KNOWN_UNITS
    smokes = [name for name in SMOKES if f"smoke:{name}" in selected]
    bundle = full or "bundle" in selected
    return {
        "full": str(full).lower(),
        "needed": str(full or bool(selected)).lower(),
        "postgres": str(full or bool(units & DB_UNITS or LIBRARY_SMOKES.intersection(smokes))).lower(),
        "node": str(full or "node" in selected).lower(),
        "build": str(bundle or bool(smokes)).lower(),
        "python": str(bundle or bool(units or smokes)).lower(),
        "native": str(full or bool(units & NATIVE_UNITS or NATIVE_SMOKES.intersection(smokes))).lower(),
        "java": str(full or "language_editor" in smokes).lower(),
        "browser": str(full or bool(smokes)).lower(),
        "bundle": str(bundle).lower(),
        "units": " ".join(f"tools.tests.test_{name}" for name in sorted(units)),
        "smokes": " ".join(f"smoke_{name}.py" for name in smokes),
    }


def main():
    plan, audit = select(
        os.environ.get("DIFF_BASE", ""), os.environ.get("DIFF_HEAD", ""), os.environ.get("IMPACT_EVENT", ""),
    )
    print("\n".join(audit), flush=True)
    selected = outputs(plan)
    count = len(SMOKES) if plan is None else len(selected["smokes"].split())
    print(f"Web editor plan ({count} Firefox scripts): {json.dumps(selected, sort_keys=True)}", flush=True)
    with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
        output.write("".join(f"{key}={value}\n" for key, value in selected.items()))


def run_units(modules):
    """Run selected modules or broad discovery, without accepting skipped gates."""
    loader = unittest.TestLoader()
    if modules:
        suite = loader.loadTestsFromNames(modules)
    else:
        suite = unittest.TestSuite(
            loader.discover("tools/tests", pattern=pattern)
            for pattern in (
                "test_browser_runner.py", "test_editor*.py", "test_webapp_*.py",
                "test_import_legacy_library.py", "test_language*.py",
            )
        )
    result = unittest.TextTestRunner().run(suite)
    # This independent offline ZIP test is opt-in; the full Firefox run
    # exercises the real LanguageTool server. No native or database skips.
    allowed_skip = "set ROCX_LANGUAGETOOL_TEST_ARCHIVE to the official ZIP"
    for test, reason in result.skipped:
        if (
            not test.id().endswith(
                "test_languagetool_runtime.StandaloneHTTPServerTests.test_readiness_check_limits_warm_requests_and_shutdown"
            )
            or reason != allowed_skip
        ):
            print(f"Required unit test skipped: {test.id()}: {reason}", file=sys.stderr)
            return 1
    return 0 if result.wasSuccessful() and result.testsRun > len(result.skipped) else 1


if __name__ == "__main__":
    if sys.argv[1:2] == ["units"]:
        sys.exit(run_units(sys.argv[2:]))
    main()
