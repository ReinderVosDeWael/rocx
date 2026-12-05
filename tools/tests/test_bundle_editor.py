"""Check the packaged inventory and atomic publication without building Svelte."""

from pathlib import Path
import tempfile
import tarfile
import unittest

from tools.bundle_editor import NATIVE_TOOLS, bundle


class EditorBundleTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.output = self.root / "output" / "editor.tar"
        self.asset = self.write("javascript/editor-demo/dist/index.html", b"<main>Editor</main>")
        self.write("javascript/editor-demo/dist/.vite/license.md", b"Vite dependencies")
        self.binary = self.write("rocx-web", b"native executable fixture")
        self.binary.chmod(0o755)
        self.write("LICENSE")
        for name in (
            "EDITOR-BUNDLE", "NATIVE-EDITOR-BUNDLE", "POSTGRES-LIBRARY",
            "POSTGRES19-QUALIFICATION", "LIBRARY-MIGRATION",
        ):
            self.write(f"docs/{name}.md")
        for name in (
            *NATIVE_TOOLS, "launch-native-editor.sh", "serve_editor_demo.py",
            "editor_rewrite.py", "language_client.py", "webapp_library.py",
            "languagetool-runtime.mjs", "languagetool_runtime.py",
        ):
            self.write(f"tools/{name}")

    def write(self, path, content=b"fixture"):
        dest = self.root / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(content)
        return dest

    def test_native_bundle_includes_executable_assets_and_no_python_or_java(self):
        bundle(self.root, self.output, self.binary)
        with tarfile.open(self.output) as package:
            entries = {item.name.removeprefix("rocx-editor/"): item for item in package}
            self.assertEqual(set(entries), {
                "bin/rocx-web", "start-editor", "LICENSE", "README.md", "POSTGRES-LIBRARY.md",
                "POSTGRES19-QUALIFICATION.md", "LIBRARY-MIGRATION.md",
                "javascript/editor-demo/dist/index.html", "javascript/editor-demo/dist/.vite/license.md",
                *(f"tools/{name}" for name in NATIVE_TOOLS),
            })
            self.assertEqual(entries["bin/rocx-web"].mode, 0o755)
            self.assertEqual(entries["start-editor"].mode, 0o755)
            self.assertEqual(entries["javascript/editor-demo/dist/index.html"].mode, 0o644)
            self.assertTrue(all(entry.isfile() for entry in entries.values()))
            self.assertEqual(package.extractfile(entries["bin/rocx-web"]).read(), self.binary.read_bytes())

    def test_working_legacy_bundle_remains_default_during_migration(self):
        bundle(self.root, self.output)
        with tarfile.open(self.output) as package:
            names = package.getnames()
            self.assertIn("rocx-editor/tools/serve_editor_demo.py", names)
            self.assertIn("rocx-editor/tools/webapp_library.py", names)
            self.assertNotIn("rocx-editor/start-editor", names)
            self.assertNotIn("rocx-editor/tools/languagetool_runtime.py", names)

    def test_missing_runtime_leaves_previous_archive_unchanged(self):
        self.output.parent.mkdir()
        self.output.write_bytes(b"existing")
        (self.root / "tools/serve-editor-services.mjs").unlink()
        with self.assertRaisesRegex(ValueError, "bundle input must be a regular file"):
            bundle(self.root, self.output, self.binary)
        self.assertEqual(self.output.read_bytes(), b"existing")
        self.assertEqual(list(self.output.parent.iterdir()), [self.output])

    def test_symlink_is_never_archived(self):
        (self.asset.parent / "unexpected").symlink_to(self.binary)
        with self.assertRaisesRegex(ValueError, "bundle asset cannot be a symlink"):
            bundle(self.root, self.output, self.binary)
        self.assertFalse(self.output.exists())
