"""Exercise optional renderer discovery without provisioning Cargo."""

from pathlib import Path
from subprocess import CalledProcessError
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

from renderer_member import main, renderer_present


class RendererMemberTests(TestCase):
    def test_absence_before_renderer_lands(self):
        with TemporaryDirectory() as directory:
            metadata = {"workspace_root": directory, "packages": [], "workspace_members": []}
            self.assertFalse(renderer_present(metadata))

    def test_renderer_must_be_the_expected_workspace_member(self):
        with TemporaryDirectory() as directory:
            manifest = Path(directory) / "crates/rocx-render/Cargo.toml"
            manifest.parent.mkdir(parents=True)
            manifest.touch()
            package = {"id": "renderer-id", "name": "rocx-render", "manifest_path": str(manifest)}
            metadata = {"workspace_root": directory, "packages": [package], "workspace_members": ["renderer-id"]}
            self.assertTrue(renderer_present(metadata))
            for inconsistent in (
                {**metadata, "packages": []},
                {**metadata, "packages": [{**package, "name": "wrong-name"}]},
                {**metadata, "packages": [{**package, "manifest_path": str(manifest.parent / "other/Cargo.toml")}]},
                {**metadata, "workspace_members": []},
            ):
                with self.subTest(metadata=inconsistent), self.assertRaisesRegex(ValueError, "workspace member"):
                    renderer_present(inconsistent)
            manifest.unlink()
            with self.assertRaisesRegex(ValueError, "workspace member"):
                renderer_present(metadata)

    def test_cargo_error_is_not_optional_absence(self):
        error = CalledProcessError(101, ["cargo", "metadata"])
        with patch("renderer_member.subprocess.check_output", side_effect=error), patch("builtins.print") as print_:
            with self.assertRaises(CalledProcessError):
                main()
            print_.assert_not_called()
