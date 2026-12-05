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
PACKAGING_AND_DOCS = {"core_python", "packed_js", "docs"}


def revision_bytes(*ids):
    return (" ".join(ids) + "\n").encode()


def raw_entry(path, status="M", old_mode="100644", new_mode="100644"):
    return f":{old_mode} {new_mode} {BASE} {HEAD} {status}\0".encode() + path + b"\0"


def modifications(paths):
    return b"".join(raw_entry(path) for path in paths.rstrip(b"\0").split(b"\0")) if paths else b""


def history(diff=b"", *, raw=None, base=BASE, checkout=None, integration=b"",
            raw_integration=None, merge_bases=None, shallow=b"false\n"):
    """Mock Git's machine-readable responses for a diverged base and PR."""
    def call(*args):
        if args == ("cat-file", "-t", base) or args == ("cat-file", "-t", HEAD):
            return b"commit\n"
        if args == ("rev-parse", "--is-shallow-repository"):
            return shallow
        if args == ("merge-base", "--all", base, HEAD):
            return revision_bytes(FORK) if merge_bases is None else merge_bases
        if args == ("rev-list", "--parents", "-n", "1", "HEAD"):
            return revision_bytes(HEAD, FORK) if checkout is None else checkout
        options = ("diff", "--no-renames", "--no-ext-diff", "--no-textconv", "--raw", "--no-abbrev", "-z")
        fork = FORK if merge_bases is None else merge_bases.decode().strip()
        if args == (*options, fork, HEAD, "--"):
            return modifications(diff) if raw is None else raw
        if args == (*options, base, MERGE, "--"):
            return modifications(integration) if raw_integration is None else raw_integration
        raise AssertionError(f"Unexpected Git query: {args}")
    return patch.object(impact, "git", side_effect=call)


class ImpactTests(TestCase):
    def test_renderer_only_qualifies_renderer_rust_and_experimental_wasm_ui(self):
        for path in ("crates/rocx-render/src/lib.rs", "crates/rocx-render/tests/page_svg.rs",
                     "crates/rocx-render/Cargo.toml", "crates/rocx-render/examples/paint_page.rs",
                     "tools/check_renderer_consumer.py"):
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path, content_only=True)[1], RENDERER)

    def test_layout_keeps_downstream_renderer_and_hosts_without_core_or_mcp(self):
        for path in ("crates/rocx-layout/src/lib.rs", "crates/rocx-layout/Cargo.toml",
                     "crates/rocx-layout/tests/fonts/EnglishWitness.ttf"):
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path)[1], LAYOUT)

    def test_core_in_both_locations_reaches_downstream_renderer_without_firefox(self):
        for path in ("src/editor.rs", "assets/default.docx", "crates/rocx-core/src/lib.rs",
                     "crates/rocx-core/assets/default.docx", "crates/rocx-core/LICENSE"):
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path)[1], ALL - {"layout_ui"})

    def test_hidden_core_layout_bridge_keeps_all_features_builds_and_layout_hosts(self):
        for root in ("", "crates/rocx-core/"):
            for path in ("src/editor/layout_bridge.rs", "src/editor/layout_bridge/stories.rs"):
                with self.subTest(path=root + path):
                    self.assertEqual(impact.classify(root + path)[1], LAYOUT | {"core_rust", "docs", "packed_js"})

    def test_core_move_preserves_catalog_docs_and_fixture_consumers(self):
        cases = {
            "Cargo.toml": ALL,
            "examples/plain.rs": PACKAGING_AND_DOCS | {"core_rust"},
            "examples/feature_parity.rs": PACKAGING_AND_DOCS | {"core_rust"},
            "examples/javascript_editor_oracle.rs": PACKAGING_AND_DOCS | {"core_rust"},
            "examples/reviewed_replacement.rs": PACKAGING_AND_DOCS | {"core_rust"},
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
                    expected = suites | {"packed_js"} if location != path else suites
                    self.assertEqual(impact.classify(location)[1], expected)

    def test_owned_hosts_and_docs(self):
        cases = {
            "docs/FORMATTING.md": {"docs"},
            "README.md": PACKAGING_AND_DOCS,
            "justfile": WASM_UI,
            "mkdocs.yml": {"docs"},
            "tools/build_docs.py": {"docs", "core_python"},
            "docs/EDITOR-RESOURCES.md": {"docs", "core_python", "packed_js"},
            "tools/check_javascript.py": {"packed_js"},
            "python/rocx/__init__.py": {"core_python", "packed_js", "docs"},
            "tests/python_bindings/test_all_features.py": {"core_python"},
            "crates/rocx-layout/python/src/lib.rs": {"layout_rust", "layout_python"},
            "crates/rocx-layout/pyproject.toml": {"layout_rust", "layout_python"},
            "crates/rocx-layout/tests/python_consumer.py": {"layout_rust", "layout_python"},
            "crates/rocx-layout/examples/next_page_sections.rs": LAYOUT,
            "crates/rocx-layout/examples/font_atlas.rs": LAYOUT | WASM_UI,
            "examples/plain.py": PACKAGING_AND_DOCS,
            "javascript/types/editor.d.ts": {"packed_js", "docs"},
            "javascript/src/lib.rs": WASM_UI | {"packed_js"},
            "javascript/src/editor.rs": WASM_UI | {"packed_js"},
            "javascript/tests/parity/editor.py": {"packed_js", "core_python"},
            "javascript/Cargo.toml": {"packed_js"},
            "javascript/Cargo.lock": {"packed_js"},
            "javascript/package.json": {"packed_js"},
            "javascript/experimental-layout/Cargo.toml": WASM_UI,
            "javascript/experimental-layout/Cargo.lock": WASM_UI,
            "javascript/experimental-layout/renderer-test.mjs": WASM_UI,
            "javascript/experimental-layout/demo/protocol.test.mjs": WASM_UI,
            "tools/serve_layout_demo.py": WASM_UI,
            "tools/serve_layout_demo.mjs": WASM_UI,
            "tools/smoke_layout_demo.mjs": WASM_UI,
            "tools/tests/serve_layout_demo.test.mjs": {"layout_wasm"},
            "crates/rocx-mcp/src/editor.rs": {"mcp"},
            "tests/mcp/requirements.txt": {"mcp"},
            "tools/mcp_parity_surface.py": {"mcp"},
            "tests/imported_editor.rs": {"core_rust"},
        }
        for path, suites in cases.items():
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path, content_only=True)[1], suites)

    def test_staged_fonts_and_licenses_keep_firefox_staging(self):
        for name in ("LICENSE-NotoSans.txt", "LICENSE.txt", "NotoSans-subset.ttf", "DejaVuSans-subset.ttf"):
            with self.subTest(name=name):
                path = "crates/rocx-layout/tests/fonts/" + name
                self.assertEqual(impact.classify(path)[1], LAYOUT | WASM_UI)

    def test_layout_docx_fixture_edits_keep_firefox_smoke(self):
        for name in (b"working-text.docx", b"physical-hyperlink-picture-linked.docx"):
            path = b"crates/rocx-layout/tests/fixtures/" + name
            with self.subTest(path=path), history(path):
                self.assertEqual(impact.select(BASE, HEAD)[0], LAYOUT | WASM_UI)

    def test_layout_fixture_renames_count_old_and_new_owners(self):
        fixture = b"crates/rocx-layout/tests/fixtures/working-text.docx"
        other = b"docs/website/layout-sample.docx"
        for old, new in ((fixture, other), (other, fixture)):
            diff = raw_entry(old, "D", "100644", "000000") + raw_entry(new, "A", "000000", "100644")
            with self.subTest(old=old, new=new), history(raw=diff):
                self.assertEqual(impact.select(BASE, HEAD)[0], LAYOUT | WASM_UI | {"docs"})

    def test_layout_fixture_notes_and_generators_keep_existing_scope(self):
        for path in ("crates/rocx-layout/tests/fixtures/working-text.md",
                     "crates/rocx-layout/tests/fixtures/generate_pinned_header_spacing.py"):
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path)[1], LAYOUT)

    def test_shared_generated_and_unowned_inputs_require_full_qualification(self):
        for path in ("Cargo.toml", "Cargo.lock", "pyproject.toml", "uv.lock", ".python-version",
                     "build.rs", ".cargo/config.toml", ".forgejo/workflows/release.yml",
                     ".forgejo/workflows/webapp.yml", "tools/ci/impact.py",
                     "tools/validate_ooxml.py", "tests/fixtures/images/sample.png",
                     "crates/rocx-core/tests/fixtures/images/sample.png",
                     "tests/mcp_parity/surface.json", "javascript/tests/parity/authoring-inventory.json",
                     "tools/smoke_release_artifacts.py", "tools/tests/test_reviewed_replacement.py",
                     "tools/webapp_new_engine.py", "tools/tests/test_webapp_new_engine.py",
                     "javascript/editor-demo/NewWorkspace.svelte",
                     "tools/migrations/new_importer.py",
                     "examples/new_generator.rs", "crates/rocx-core/examples/new_generator.rs",
                     "crates/rocx-core/examples/plain.py", "future_renderer/render.rs", "UNOWNED.md"):
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path)[1], ALL)

    def test_known_web_editor_paths_are_qualified_by_separate_workflow(self):
        for path in ("tools/serve_editor_demo.py", "tools/webapp_library.py", "tools/bundle_editor.py",
                     "tools/tests/test_webapp_library_http.py", "tools/tests/test_editor_rewrite.py",
                     "tools/tests/test_import_legacy_library.py", "tools/migrations/import_legacy_library.py",
                     "javascript/editor-demo/SavedDocuments.svelte", "javascript/editor-demo/package.json",
                     "javascript/editor-demo/package-lock.json", "javascript/editor-demo/vite.config.js",
                     "docs/EDITOR-BUNDLE.md", "docs/POSTGRES-LIBRARY.md",
                     "docs/LIBRARY-MIGRATION.md", "docs/POSTGRES19-QUALIFICATION.md"):
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path, content_only=True), ("separate Web editor workflow", set()))

    def test_mixed_editor_tools_justfile_and_readme_preserve_both_routes(self):
        with history(b"tools/webapp_library.py\0tools/tests/test_webapp_library_http.py\0"
                     b"README.md\0justfile\0"):
            suites, audit = impact.select(BASE, HEAD)
        self.assertEqual(suites, PACKAGING_AND_DOCS | WASM_UI)
        self.assertIn('"tools/webapp_library.py": separate Web editor workflow [M 100644/100644] -> none', audit)

    def test_mixed_layout_bridge_example_and_checkers_keep_native_and_browser_gates(self):
        with history(b"crates/rocx-core/src/editor/layout_bridge/font_sizes.rs\0"
                     b"crates/rocx-layout/examples/locked_weight_control/oracle.rs\0"
                     b"tools/check_renderer_consumer.py\0"
                     b"javascript/experimental-layout/renderer-consumer.mjs\0"):
            suites, _ = impact.select(BASE, HEAD)
        self.assertEqual(suites, LAYOUT | {"core_rust", "docs", "layout_ui", "packed_js"})

    def test_new_or_deleted_unknown_file_among_owned_paths_selects_every_suite(self):
        for status, old, new in (("A", "000000", "100644"), ("D", "100644", "000000")):
            with self.subTest(status=status), history(
                raw=raw_entry(b"tools/webapp_new_engine.py", status, old, new)
                + raw_entry(b"tools/webapp_history.py")
            ):
                suites, audit = impact.select(BASE, HEAD)
                self.assertEqual(suites, ALL)
                self.assertIn("unknown path", audit[-1])

    def test_new_unknown_editor_frontend_does_not_inherit_web_only_route(self):
        with history(b"javascript/editor-demo/NewWorkspace.svelte\0"
                     b"javascript/editor-demo/SavedDocuments.svelte\0"):
            suites, audit = impact.select(BASE, HEAD)
        self.assertEqual(suites, ALL)
        self.assertIn("unknown Web editor path", audit[1])

    def test_editor_changes_do_not_narrow_core_editor_contracts(self):
        with history(b"crates/rocx-core/src/editor.rs\0javascript/editor-demo/SavedDocuments.svelte\0"
                     b"tools/tests/test_webapp_library_http.py\0"):
            suites, _ = impact.select(BASE, HEAD)
        self.assertEqual(suites, ALL - {"layout_ui"})

    def test_consumer_regression_files_enable_their_workflow_steps(self):
        cases = {
            b"tools/tests/test_catalog_validation.py": {"packed_js"},
            b"tools/tests/test_serve_layout_demo.py": {"layout_wasm"},
            b"tools/tests/test_serve_layout_demo.py\0tools/serve_layout_demo.py": WASM_UI,
        }
        for paths, expected in cases.items():
            with self.subTest(paths=paths), history(paths):
                self.assertEqual(impact.select(BASE, HEAD)[0], expected)

    def test_layout_staging_test_structural_changes_keep_packed_provenance(self):
        path = b"tools/tests/test_serve_layout_demo.py"
        with history(raw=raw_entry(path, "A", "000000", "100644")):
            self.assertEqual(impact.select(BASE, HEAD)[0], {"layout_wasm", "packed_js"})
        with history(raw=raw_entry(path, "T", "100644", "120000")):
            self.assertEqual(impact.select(BASE, HEAD)[0], ALL)

    def test_pr_diff_uses_fork_and_counts_both_paths_of_a_move(self):
        # A layout-to-MCP move is a layout deletion plus an MCP addition.
        with history(raw=raw_entry(b"crates/rocx-mcp/src/new\nname.rs", "A", "000000", "100644")
                     + raw_entry(b"crates/rocx-layout/src/old.rs", "D", "100644", "000000")):
            suites, audit = impact.select(BASE, HEAD)
        self.assertEqual(suites, LAYOUT | {"mcp"})
        self.assertIn(f"{FORK}..{HEAD}", audit[0])
        self.assertIn(r"new\nname.rs", audit[-1])

    def test_rename_out_of_core_examples_preserves_deleted_path_owners(self):
        with history(raw=raw_entry(b"crates/rocx-core/examples/plain.rs", "D", "100644", "000000")
                     + raw_entry(b"tools/webapp_history.py", "A", "000000", "100644")):
            suites, audit = impact.select(BASE, HEAD)
        self.assertEqual(suites, PACKAGING_AND_DOCS | {"core_rust"})
        self.assertIn("core Rust examples", audit[1])

    def test_deleting_shared_fixture_alone_still_requires_full_qualification(self):
        with history(raw=raw_entry(b"crates/rocx-core/tests/fixtures/images/sample.png", "D", "100644", "000000")):
            suites, audit = impact.select(BASE, HEAD)
        self.assertEqual(suites, ALL)
        self.assertIn("shared input", audit[1])

    def test_structural_tool_changes_keep_packed_provenance(self):
        for status, old, new in (("A", "000000", "100644"), ("D", "100644", "000000"),
                                 ("M", "100644", "100755")):
            with self.subTest(status=status), history(raw=raw_entry(b"tools/webapp_history.py", status, old, new)):
                suites, audit = impact.select(BASE, HEAD)
                self.assertEqual(suites, {"packed_js"})
                self.assertIn(f"[{status} {old}/{new}]", audit[1])

    def test_tool_rename_and_integration_typechange_are_not_content_edits(self):
        old = b"tools/webapp_history.py"
        new = b"tools/webapp_library.py"
        with history(raw=raw_entry(old, "D", "100644", "000000")
                     + raw_entry(new, "A", "000000", "100644")):
            suites, _ = impact.select(BASE, HEAD)
        self.assertEqual(suites, {"packed_js"})
        with history(old, checkout=revision_bytes(MERGE, BASE, HEAD),
                     raw_integration=raw_entry(old, "T", "100644", "120000")):
            suites, audit = impact.select(BASE, HEAD)
        self.assertEqual(suites, ALL)
        self.assertIn("T 100644/120000", audit[-1])

    def test_new_and_modified_symlinks_also_require_full_qualification(self):
        for status, old in (("A", "000000"), ("M", "120000")):
            with self.subTest(status=status), history(raw=raw_entry(b"tools/webapp_history.py", status, old, "120000")):
                suites, _ = impact.select(BASE, HEAD)
                self.assertEqual(suites, ALL)

    def test_same_head_does_not_reuse_selection_across_base_changes(self):
        checkout = revision_bytes(HEAD, BASE)
        with history(b"docs/FORMATTING.md\0", merge_bases=revision_bytes(BASE), checkout=checkout):
            scoped, scoped_audit = impact.select(BASE, HEAD)
        with history(b"docs/FORMATTING.md\0.pre-commit-config.yaml\0", base=MERGE,
                     checkout=checkout):
            full, full_audit = impact.select(MERGE, HEAD)
        self.assertEqual(scoped, {"docs"})
        self.assertEqual(full, ALL)
        self.assertIn(f"{BASE}..{HEAD}", scoped_audit[0])
        self.assertIn(f"{FORK}..{HEAD}", full_audit[0])

    def test_selector_and_its_tests_cannot_skip_the_job_that_runs_them(self):
        for path in (b"tools/ci/impact.py", b"tools/ci/test_impact.py"):
            with self.subTest(path=path), history(path + b"\0"):
                suites, _ = impact.select(BASE, HEAD)
            self.assertEqual(suites, ALL)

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
            (history(raw=raw_entry(b"docs/STYLES.md")[:-1]), "malformed"),
            (history(raw=b"invalid\0docs/STYLES.md\0"), "raw diff record"),
            (history(raw=raw_entry(b"docs/STYLES.md", "M", "000000", "100644")), "inconsistent modes"),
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

    def test_editor_only_diff_emits_all_false_not_missing_outputs(self):
        with TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            with history(b"tools/tests/test_webapp_library_http.py\0tools/webapp_library.py\0"
                         b"docs/POSTGRES-LIBRARY.md\0javascript/editor-demo/SavedDocuments.svelte\0"), patch.dict(
                impact.os.environ, {"PR_BASE": BASE, "PR_HEAD": HEAD, "GITHUB_OUTPUT": str(output)}
            ), patch("builtins.print") as summary:
                impact.main()
            summary.assert_called_once()
            self.assertIn("Selected suites: none", summary.call_args.args[0])
            actual = dict(line.split("=") for line in output.read_text().splitlines())
        self.assertEqual(actual, dict.fromkeys(ALL, "false"))
