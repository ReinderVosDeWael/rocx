import io
from pathlib import Path
import subprocess
import unittest
from contextlib import redirect_stderr
from unittest.mock import patch

from tools.ci import webapp_impact as impact


BASE, HEAD, COMMON, MERGE = (character * 40 for character in "abcd")


def git_history(*diffs, checkout=HEAD, shallow=b"false\n", merge_bases=COMMON):
    revisions = checkout if checkout != MERGE else f"{MERGE} {BASE} {HEAD}"
    return patch.object(impact, "git", side_effect=[
        b"commit\n", b"commit\n", shallow, merge_bases.encode(), revisions.encode(), *diffs,
    ])


def plan_for(*paths, event="pull_request"):
    diff = b"".join(b"M\0" + path.encode() + b"\0" for path in paths)
    with git_history(diff, merge_bases=BASE if event == "push" else COMMON):
        checks, _ = impact.select(BASE, HEAD, event)
    return impact.outputs(checks)


class WebappScopeTests(unittest.TestCase):
    def check_flags(self, plan, *enabled):
        flags = {key for key, value in plan.items() if value == "true"}
        self.assertEqual(flags, set(enabled))

    def test_docs_have_no_webapp_execution_job(self):
        self.check_flags(plan_for("docs/website/getting-started.md", "docs/PLAN.md"))

    def test_main_runs_full_checks_only_when_affected_or_uncertain(self):
        for path, expected in (
            ("docs/PLAN.md", "false"),
            ("crates/rocx-render/src/lib.rs", "false"),
            ("javascript/editor-demo/proofread.test.mjs", "true"),
            ("docs/EDITOR-BUNDLE.md", "true"),
            ("unknown.txt", "true"),
        ):
            with self.subTest(path=path):
                plan = plan_for(path, event="push")
                self.assertEqual(plan["full"], expected)
                self.assertEqual(plan["needed"], expected)

    def test_other_products_sources_do_not_run_webapp(self):
        self.check_flags(plan_for(
            "crates/rocx-layout/src/lib.rs", "crates/rocx-mcp/src/lib.rs",
            "crates/rocx-render/src/lib.rs", "javascript/experimental-layout/demo/app.mjs",
        ))

    def test_node_test_only_needs_no_build_or_python(self):
        self.check_flags(plan_for("javascript/editor-demo/proofread.test.mjs"), "needed", "node")

    def test_text_copy_uses_firefox_and_bundle_without_native_postgres_or_java(self):
        plan = plan_for("javascript/editor-demo/TextEditingTools.svelte")
        self.check_flags(plan, "needed", "build", "python", "browser", "bundle")
        self.assertEqual(plan["smokes"], "smoke_text_editing_tools.py")
        self.assertEqual(plan["units"], "")

    def test_proofreading_selects_only_proofreading_suites(self):
        plan = plan_for("tools/language_client.py", "javascript/editor-demo/proofread.mjs")
        self.check_flags(plan, "needed", "node", "build", "python", "native", "java", "browser", "bundle")
        self.assertEqual(plan["units"], "tools.tests.test_language_client tools.tests.test_language_http")
        self.assertEqual(plan["smokes"], "smoke_language_editor.py")

    def test_durable_history_uses_real_postgres_and_native_library_smokes(self):
        plan = plan_for("tools/webapp_library.py", "javascript/editor-demo/SavedDocuments.svelte")
        self.check_flags(plan, "needed", "postgres", "build", "python", "native", "browser", "bundle")
        self.assertEqual(set(plan["units"].split()), {
            "tools.tests.test_import_legacy_library", "tools.tests.test_webapp_library",
            "tools.tests.test_webapp_library_http",
        })
        self.assertEqual(plan["smokes"], "smoke_library_editor.py smoke_library_conflict.py")

    def test_transient_history_does_not_use_postgres(self):
        plan = plan_for("tools/webapp_history.py", "javascript/editor-demo/RevisionHistory.svelte")
        self.check_flags(plan, "needed", "build", "python", "native", "browser", "bundle")
        self.assertEqual(set(plan["units"].split()), {
            "tools.tests.test_webapp_format_routes", "tools.tests.test_webapp_history",
        })
        self.assertEqual(
            plan["smokes"],
            "smoke_core_review.py smoke_format_editor.py smoke_paragraph_editor.py smoke_direct_write.py",
        )

    def test_shared_writer_tabs_keep_all_browser_journeys(self):
        plan = plan_for("javascript/editor-demo/WriterTabs.svelte")
        self.check_flags(plan, "needed", "postgres", "build", "python", "native", "java", "browser", "bundle")
        self.assertIn("smoke_writer_toolbar.py", plan["smokes"].split())
        self.assertEqual(len(plan["smokes"].split()), len(impact.SMOKES))

    def test_service_only_change_gets_production_build_bundle_and_relevant_units(self):
        plan = plan_for("tools/webapp_history.py")
        self.check_flags(plan, "needed", "build", "python", "native", "bundle")
        self.assertEqual(plan["smokes"], "")
        self.assertEqual(set(plan["units"].split()), {
            "tools.tests.test_webapp_format_routes", "tools.tests.test_webapp_history",
        })

    def test_packaged_docs_get_bundle_only_without_native_or_browser(self):
        for path in impact.PACKAGED_DOCS:
            with self.subTest(path=path):
                self.check_flags(plan_for(path), "needed", "build", "python", "bundle")

    def test_shipped_module_and_build_inputs_always_check_the_bundle(self):
        root = Path(__file__).resolve().parents[2]
        shipped = [
            "tools/serve_editor_demo.py", "tools/editor_rewrite.py", "tools/language_client.py",
            "tools/bundle_editor.py", "tools/check_editor_bundle.py",
            "README.md", "LICENSE", "justfile", "pyproject.toml", "uv.lock",
            "javascript/editor-demo/index.html", "javascript/editor-demo/package.json",
            "javascript/editor-demo/package-lock.json", "javascript/editor-demo/vite.config.js",
            "python/rocx/editor.py", "crates/rocx-core/src/lib.rs",
            *(p.relative_to(root).as_posix() for p in (root / "tools").glob("webapp_*.py")),
            *(
                p.relative_to(root).as_posix()
                for p in (root / "javascript/editor-demo").iterdir()
                if p.suffix in {".css", ".svelte", ".mjs"} and not p.name.endswith(".test.mjs")
            ),
        ]
        for path in shipped:
            with self.subTest(path=path):
                plan = plan_for(path)
                for gate in ("bundle", "build", "python"):
                    self.assertEqual(plan[gate], "true")

    def test_migration_does_not_need_native_editor_or_firefox(self):
        plan = plan_for("tools/migrations/import_legacy_library.py")
        self.check_flags(plan, "needed", "postgres", "python")
        self.assertEqual(plan["units"], "tools.tests.test_import_legacy_library")

    def test_test_only_fixture_change_reaches_consumer_modules(self):
        plan = plan_for("tools/tests/test_webapp_core_http.py")
        self.check_flags(plan, "needed", "postgres", "python", "native")
        self.assertEqual(set(plan["units"].split()), {
            "tools.tests.test_webapp_core_http", "tools.tests.test_webapp_direct_write",
            "tools.tests.test_webapp_format_routes", "tools.tests.test_webapp_history",
            "tools.tests.test_webapp_library_http",
        })

    def test_tracked_edit_changes_keep_format_route_contracts(self):
        plan = plan_for("tools/webapp_tracked_edits.py")
        self.assertIn("tools.tests.test_webapp_format_routes", plan["units"].split())
        self.assertEqual(plan["smokes"], "smoke_paragraph_editor.py")
        self.assertEqual(plan["bundle"], "true")

    def test_browser_runner_unit_change_needs_postgres_but_not_firefox_java_or_native(self):
        plan = plan_for("tools/tests/test_browser_runner.py")
        self.check_flags(plan, "needed", "python", "postgres")
        self.assertEqual(plan["units"], "tools.tests.test_browser_runner")
        self.assertEqual(plan["smokes"], "")
        self.assertEqual(
            plan_for("tools/check_editor_browser.py", "tools/tests/test_browser_runner.py"),
            impact.outputs(None),
        )

    def test_native_format_change_does_not_require_database_or_java(self):
        plan = plan_for("tools/webapp_formatting.py")
        self.check_flags(plan, "needed", "build", "python", "native", "browser", "bundle")
        self.assertEqual(plan["smokes"], "smoke_format_editor.py smoke_paragraph_editor.py")

    def test_shared_or_unknown_paths_cannot_narrow(self):
        paths = (
            "tools/smoke_paragraph_boundaries.py", "tools/webapp_paragraph_boundaries.py",
            "tools/serve_editor_demo.py", "tools/webapp_core_edits.py", "tools/check_editor_browser.py",
            "tools/check_editor_bundle.py", "tools/bundle_editor.py", "tools/run_editor_stack.py",
            "tools/languagetool_runtime.py", "services/languagetool/server.properties",
            "services/postgres/README.md", "compose.yaml", "LICENSE",
            "Cargo.toml", "Cargo.lock", "crates/rocx-layout/Cargo.toml", "pyproject.toml",
            "uv.lock", ".python-version",
            "python/rocx/editor.py", "crates/rocx-core/src/python_bindings.rs",
            "crates/rocx-core/assets/defaults.xml", "javascript/editor-demo/App.svelte",
            "javascript/editor-demo/PreserveReview.svelte", "javascript/editor-demo/package-lock.json",
            "tools/ci/webapp_impact.py", ".forgejo/workflows/webapp.yml", "unknown\npath",
        )
        for path in paths:
            with self.subTest(path=path):
                self.check_flags(
                    plan_for(path, "javascript/editor-demo/proofread.test.mjs"),
                    "full", "needed", "postgres", "node", "build", "python", "native", "java", "browser", "bundle",
                )


class WebappDiffTests(unittest.TestCase):
    def test_verified_integration_merge_includes_additional_changes(self):
        with git_history(
            b"M\0javascript/editor-demo/proofread.test.mjs\0", b"A\0uv.lock\0", checkout=MERGE,
        ) as git:
            plan, audit = impact.select(BASE, HEAD)
        self.assertIsNone(plan)
        self.assertEqual(audit[:2], [f"Diff {COMMON}..{HEAD}", f"Diff {BASE}..{MERGE}"])
        self.assertIn("--no-renames", git.call_args.args)

    def test_rename_deletion_type_change_or_malformed_diff_is_full(self):
        for diff in (
            b"D\0docs/PLAN.md\0", b"D\0docs/PLAN.md\0A\0docs/ANOTHER.md\0",
            b"T\0docs/PLAN.md\0", b"M\0docs/PLAN.md", b"M\0\0", b"", b"M\0bad-\xff\0",
        ):
            with self.subTest(diff=diff), git_history(diff):
                plan, audit = impact.select(BASE, HEAD)
                self.assertIsNone(plan)
                self.assertTrue(audit[0].startswith("Full qualification:"))

    def test_missing_unrelated_or_ambiguous_history_is_full(self):
        cases = (
            ("", HEAD, {}),
            (BASE, "HEAD", {}),
            (BASE, HEAD, {"shallow": b"true\n"}),
            (BASE, HEAD, {"merge_bases": ""}),
            (BASE, HEAD, {"merge_bases": f"{COMMON}\n{BASE}"}),
            (BASE, HEAD, {"checkout": COMMON}),
        )
        for base, head, overrides in cases:
            with self.subTest(base=base, head=head, overrides=overrides), git_history(**overrides):
                plan, _ = impact.select(base, head)
                self.assertIsNone(plan)

    def test_git_failure_cannot_narrow(self):
        error = subprocess.CalledProcessError(128, ["git", "merge-base"])
        with patch.object(impact, "git", side_effect=[b"commit\n", b"commit\n", b"false\n", error]):
            plan, audit = impact.select(BASE, HEAD)
        self.assertIsNone(plan)
        self.assertIn("Git merge-base failed", audit[0])

    def test_uncertain_push_range_and_dispatch_cannot_narrow(self):
        with git_history(b"M\0docs/PLAN.md\0"):
            plan, audit = impact.select(BASE, HEAD, "push")
        self.assertIsNone(plan)
        self.assertIn("push checkout or ancestry", audit[0])
        self.assertIsNone(impact.select(BASE, HEAD, "workflow_dispatch")[0])


class WebappUnitGateTests(unittest.TestCase):
    def test_selected_unit_skip_fails_qualification(self):
        class SkippedLibrary(unittest.TestCase):
            def runTest(self):
                self.skipTest("No PostgreSQL test database")

        stderr = io.StringIO()
        with (
            patch.object(unittest.TestLoader, "loadTestsFromNames", return_value=SkippedLibrary()),
            redirect_stderr(stderr),
        ):
            result = impact.run_units(["tools.tests.test_webapp_library"])
        self.assertEqual(result, 1)
        self.assertIn("Required unit test skipped", stderr.getvalue())
