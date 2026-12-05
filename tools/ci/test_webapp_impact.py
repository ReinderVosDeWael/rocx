import io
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


def plan_for(*paths):
    diff = b"".join(b"M\0" + path.encode() + b"\0" for path in paths)
    with git_history(diff):
        checks, _ = impact.select(BASE, HEAD)
    return impact.outputs(checks)


class WebappScopeTests(unittest.TestCase):
    def check_flags(self, plan, *enabled):
        flags = {key for key, value in plan.items() if value == "true"}
        self.assertEqual(flags, set(enabled))

    def test_docs_have_no_webapp_execution_job(self):
        self.check_flags(plan_for("docs/website/getting-started.md", "docs/PLAN.md"))

    def test_other_products_sources_do_not_run_webapp(self):
        self.check_flags(plan_for(
            "crates/rocx-layout/src/lib.rs", "crates/rocx-mcp/src/lib.rs",
            "crates/rocx-render/src/lib.rs", "javascript/experimental-layout/demo/app.mjs",
        ))

    def test_node_test_only_needs_no_build_or_python(self):
        self.check_flags(plan_for("javascript/editor-demo/proofread.test.mjs"), "needed", "node")

    def test_text_copy_uses_firefox_without_native_postgres_or_java(self):
        plan = plan_for("javascript/editor-demo/TextEditingTools.svelte")
        self.check_flags(plan, "needed", "build", "python", "browser")
        self.assertEqual(plan["smokes"], "smoke_text_editing_tools.py")
        self.assertEqual(plan["units"], "")

    def test_proofreading_selects_only_proofreading_suites(self):
        plan = plan_for("tools/language_client.py", "javascript/editor-demo/proofread.mjs")
        self.check_flags(plan, "needed", "node", "build", "python", "native", "java", "browser")
        self.assertEqual(plan["units"], "tools.tests.test_language_client tools.tests.test_language_http")
        self.assertEqual(plan["smokes"], "smoke_language_editor.py")

    def test_durable_history_uses_real_postgres_and_native_library_smokes(self):
        plan = plan_for("tools/webapp_library.py", "javascript/editor-demo/SavedDocuments.svelte")
        self.check_flags(plan, "needed", "postgres", "build", "python", "native", "browser")
        self.assertEqual(set(plan["units"].split()), {
            "tools.tests.test_import_legacy_library", "tools.tests.test_webapp_library",
            "tools.tests.test_webapp_library_http",
        })
        self.assertEqual(plan["smokes"], "smoke_library_editor.py smoke_library_conflict.py")

    def test_transient_history_does_not_use_postgres(self):
        plan = plan_for("tools/webapp_history.py", "javascript/editor-demo/RevisionHistory.svelte")
        self.check_flags(plan, "needed", "build", "python", "native", "browser")
        self.assertEqual(set(plan["units"].split()), {
            "tools.tests.test_webapp_format_routes", "tools.tests.test_webapp_history",
        })
        self.assertEqual(plan["smokes"], "smoke_core_review.py")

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

    def test_native_format_change_does_not_require_database_or_java(self):
        plan = plan_for("tools/webapp_formatting.py")
        self.check_flags(plan, "needed", "build", "python", "native", "browser")
        self.assertEqual(plan["smokes"], "smoke_format_editor.py smoke_paragraph_editor.py")

    def test_shared_or_unknown_paths_cannot_narrow(self):
        paths = (
            "tools/smoke_paragraph_boundaries.py", "tools/webapp_paragraph_boundaries.py",
            "tools/serve_editor_demo.py", "tools/webapp_core_edits.py", "tools/check_editor_browser.py",
            "tools/check_editor_bundle.py", "tools/bundle_editor.py", "tools/run_editor_stack.py",
            "tools/languagetool_runtime.py", "services/languagetool/server.properties",
            "services/postgres/README.md", "compose.yaml", "LICENSE", *impact.PACKAGED_DOCS,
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
                    "full", "needed", "postgres", "node", "build", "python", "native", "java", "browser",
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
