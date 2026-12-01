"""Behavioral tests for CI selection without hosted event data."""

from pathlib import Path
from subprocess import CalledProcessError
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

import impact


BASE = "a" * 40
HEAD = "b" * 40
FORK = "c" * 40
MERGE = "d" * 40
ALL = {
    "core_rust", "layout_rust", "renderer_rust", "core_python", "layout_python",
    "packed_js", "layout_wasm", "layout_ui", "mcp", "docs",
}
LAYOUT = {"layout_rust", "layout_python", "renderer_rust", "layout_wasm"}
WASM_UI = {"layout_wasm", "layout_ui"}
RENDERER = {"renderer_rust"} | WASM_UI


def revision_bytes(*ids):
    return (" ".join(ids) + "\n").encode()


def history(diff, *, checkout=None, integration=b"", merge_bases=None, shallow=b"false\n"):
    """Mock Git's machine-readable responses for a diverged base and PR."""
    def call(*args):
        if args == ("cat-file", "-t", BASE) or args == ("cat-file", "-t", HEAD):
            return b"commit\n"
        if args == ("rev-parse", "--is-shallow-repository"):
            return shallow
        if args == ("merge-base", "--all", BASE, HEAD):
            return revision_bytes(FORK) if merge_bases is None else merge_bases
        if args == ("rev-list", "--parents", "-n", "1", "HEAD"):
            return revision_bytes(HEAD, FORK) if checkout is None else checkout
        options = ("diff", "--no-renames", "--no-ext-diff", "--no-textconv", "--name-only", "-z")
        if args == (*options, FORK, HEAD, "--"):
            return diff
        if args == (*options, BASE, MERGE, "--"):
            return integration
        raise AssertionError(f"Unexpected Git query: {args}")
    return patch.object(impact, "git", side_effect=call)


class ImpactTests(TestCase):
    def test_renderer_only_qualifies_renderer_rust_and_experimental_wasm_ui(self):
        for path in ("crates/rocx-render/src/lib.rs", "crates/rocx-render/tests/page_svg.rs",
                     "crates/rocx-render/Cargo.toml", "crates/rocx-render/examples/paint_page.rs"):
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path)[1], RENDERER)

    def test_layout_keeps_downstream_renderer_and_hosts_without_core_or_mcp(self):
        for path in ("crates/rocx-layout/src/lib.rs", "crates/rocx-layout/Cargo.toml",
                     "crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf"):
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path)[1], LAYOUT)

    def test_core_in_both_locations_reaches_downstream_renderer_without_firefox(self):
        for path in ("src/editor.rs", "assets/default.docx", "crates/rocx-core/src/lib.rs",
                     "crates/rocx-core/assets/default.docx", "crates/rocx-core/LICENSE"):
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path)[1], ALL - {"layout_ui"})

    def test_core_move_preserves_catalog_docs_and_fixture_consumers(self):
        cases = {
            "Cargo.toml": ALL,
            "examples/plain.rs": ALL,
            "examples/all_features.rs": ALL,
            "examples/showcase/coverage.json": ALL,
            "tests/fixtures/images/sample.png": ALL,
            "tests/javascript_parity/drawings.rs": ALL,
            "tests/support/mod.rs": ALL,
            "tests/authoring_builders.rs": {"core_rust", "core_python", "packed_js", "docs"},
            "tests/run_format_builders.rs": {"core_rust", "core_python", "packed_js", "docs"},
            "tests/imported_editor.rs": {"core_rust"},
        }
        for path, suites in cases.items():
            for location in (path, f"crates/rocx-core/{path}"):
                with self.subTest(location=location):
                    self.assertEqual(impact.classify(location)[1], suites)

    def test_owned_hosts_and_docs(self):
        cases = {
            "docs/FORMATTING.md": {"docs"},
            "mkdocs.yml": {"docs"},
            "tools/build_docs.py": {"docs", "core_python"},
            "docs/EDITOR-RESOURCES.md": {"docs", "core_python", "packed_js"},
            "python/rocx/__init__.py": {"core_python", "packed_js", "docs"},
            "tests/python_bindings/test_all_features.py": {"core_python"},
            "crates/rocx-layout/python/src/lib.rs": {"layout_rust", "layout_python"},
            "crates/rocx-layout/pyproject.toml": {"layout_rust", "layout_python"},
            "crates/rocx-layout/tests/python_consumer.py": {"layout_rust", "layout_python"},
            "javascript/types/editor.d.ts": {"packed_js", "docs"},
            "javascript/tests/parity/editor.py": {"packed_js", "core_python"},
            "javascript/Cargo.toml": {"packed_js"},
            "javascript/Cargo.lock": {"packed_js"},
            "javascript/package.json": {"packed_js"},
            "javascript/experimental-layout/Cargo.toml": WASM_UI,
            "javascript/experimental-layout/Cargo.lock": WASM_UI,
            "javascript/experimental-layout/renderer-test.mjs": WASM_UI,
            "javascript/experimental-layout/demo/protocol.test.mjs": WASM_UI,
            "tools/serve_layout_demo.py": WASM_UI,
            "crates/rocx-mcp/src/editor.rs": {"mcp"},
            "tests/mcp/requirements.txt": {"mcp"},
            "tools/mcp_parity_surface.py": {"mcp"},
            "tests/imported_editor.rs": {"core_rust"},
        }
        for path, suites in cases.items():
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path)[1], suites)

    def test_shared_generated_and_unowned_inputs_require_full_qualification(self):
        for path in ("Cargo.toml", "Cargo.lock", "pyproject.toml", "uv.lock", ".python-version",
                     ".forgejo/workflows/release.yml", "tools/ci/impact.py",
                     "tools/validate_ooxml.py", "tests/fixtures/images/sample.png",
                     "tests/mcp_parity/surface.json", "javascript/tests/parity/authoring-inventory.json",
                     "future_renderer/render.rs", "UNOWNED.md"):
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path)[1], ALL)

    def test_pr_diff_uses_fork_and_counts_both_paths_of_a_move(self):
        # A layout-to-MCP move is a layout deletion plus an MCP addition.
        with history(b"crates/rocx-mcp/src/new\nname.rs\0crates/rocx-layout/src/old.rs\0"):
            suites, audit = impact.select(BASE, HEAD)
        self.assertEqual(suites, LAYOUT | {"mcp"})
        self.assertIn(f"{FORK}..{HEAD}", audit[0])
        self.assertIn(r"new\nname.rs", audit[-1])

    def test_merge_checkout_includes_integration_delta(self):
        with history(b"docs/FORMATTING.md\0", checkout=revision_bytes(MERGE, BASE, HEAD),
                     integration=b"javascript/Cargo.toml\0"):
            suites, audit = impact.select(BASE, HEAD)
        self.assertEqual(suites, {"docs", "packed_js"})
        self.assertIn(f"{BASE}..{MERGE}", audit[1])

    def test_unavailable_or_ambiguous_diff_requires_full_qualification(self):
        cases = [
            (history(b"", merge_bases=b""), "one merge base"),
            (history(b"", merge_bases=revision_bytes(FORK, MERGE)), "one merge base"),
            (history(b"", shallow=b"true\n"), "shallow or unknown"),
            (history(b"", checkout=revision_bytes(MERGE, FORK, HEAD)), "neither the event head"),
            (history(b"docs/STYLES.md"), "malformed"),
            (history(b"\xff\0"), "utf-8"),
            (history(b""), "empty PR diff"),
            (patch.object(impact, "git", side_effect=CalledProcessError(
                128, ["git", "cat-file", "-t", BASE])), "Git cat-file failed"),
        ]
        for mock_git, reason in cases:
            with self.subTest(reason=reason), mock_git:
                suites, audit = impact.select(BASE, HEAD)
                self.assertEqual(suites, ALL)
                self.assertIn(reason, audit[0])

        for invalid in ("", "--all", "a" * 39):
            with self.subTest(base=invalid), patch.object(impact, "git") as git:
                suites, audit = impact.select(invalid, HEAD)
                self.assertEqual(suites, ALL)
                self.assertIn("missing or invalid event base/head", audit[0])
                git.assert_not_called()

    def test_output_protocol_only_emits_known_suite_booleans(self):
        with TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            with history(b"crates/rocx-render/src/lib.rs\0"), patch.dict(
                impact.os.environ, {"PR_BASE": BASE, "PR_HEAD": HEAD, "GITHUB_OUTPUT": str(output)}
            ), patch("builtins.print"):
                impact.main()
            actual = dict(line.split("=") for line in output.read_text().splitlines())
        self.assertEqual(actual, {suite: str(suite in RENDERER).lower() for suite in ALL})
