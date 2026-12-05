"""Exercise layout demo staging with and without the parity package."""

from hashlib import sha256
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from tools import serve_layout_demo as demo


class LayoutDemoStagingTests(unittest.TestCase):
    package = {"rocx.js": b"export default function init() {}", "rocx_bg.wasm": b"\0asm"}

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.scratch = Path(scratch.name)
        self.dest = self.scratch / "demo"
        self.dest.mkdir()
        self.verified = self.scratch / "verified"
        source = self.verified / "pkg"
        source.mkdir(parents=True)
        for name, data in self.package.items():
            (source / name).write_bytes(data)
        (self.verified / "SHA256SUMS").write_text(
            "".join(f"{sha256(data).hexdigest()}  {name}\n" for name, data in self.package.items()),
            encoding="ascii",
        )

    @staticmethod
    def native_atlas(command, **kwargs):
        if "font_atlas" in command:
            kwargs["stdout"].write(b"{}")

    def assert_demo_assets(self):
        font_dir = demo.FIXTURES / "fonts"
        for stem, font in (("font", "DejaVuSans-subset.ttf"), ("alternate-font", "NotoSans-subset.ttf")):
            self.assertEqual((self.dest / f"{stem}.ttf").read_bytes(), (font_dir / font).read_bytes())
            self.assertEqual((self.dest / f"{stem}-atlas.json").read_bytes(), b"{}")
        self.assertTrue((self.dest / "working-text.docx").is_file())
        self.assertTrue((self.dest / "layout-worker.mjs").is_file())

    def test_verified_package_keeps_demo_assets_without_a_wasm_rebuild(self):
        with (
            patch.object(demo.shutil, "which") as which,
            patch.object(demo.subprocess, "run", side_effect=self.native_atlas) as run,
        ):
            demo.stage(self.dest, self.verified)

        which.assert_not_called()
        self.assertEqual(run.call_count, 2)
        for call in run.call_args_list:
            self.assertIn("font_atlas", call.args[0])
        self.assert_demo_assets()
        for name, data in self.package.items():
            self.assertEqual((self.dest / "pkg" / name).read_bytes(), data)

    def test_staging_rejects_a_changed_glue_or_wasm_file(self):
        for name, data in self.package.items():
            with self.subTest(name=name):
                source = self.verified / "pkg" / name
                source.write_bytes(b"different")
                with self.assertRaisesRegex(SystemExit, "differs from the parity build"):
                    demo.stage_verified_package(self.scratch / name, self.verified)
                source.write_bytes(data)

    def test_standalone_still_builds_wasm_and_runs_bindgen(self):
        cli = "/example/wasm-bindgen"
        with (
            patch.object(demo.shutil, "which", return_value=cli),
            patch.object(demo.subprocess, "check_output", return_value="wasm-bindgen 0.2.130\n") as version,
            patch.object(demo.subprocess, "run", side_effect=self.native_atlas) as run,
        ):
            demo.stage(self.dest)

        version.assert_called_once_with([cli, "--version"], text=True)
        build, bindings = [call.args[0] for call in run.call_args_list[-2:]]
        self.assertEqual(build[:4], ["cargo", "build", "--locked", "--release"])
        self.assertIn("wasm32-unknown-unknown", build)
        self.assertEqual(bindings[:7], [cli, "--target", "web", "--out-dir", self.dest / "pkg", "--out-name", "rocx"])
        self.assert_demo_assets()


if __name__ == "__main__":
    unittest.main()
