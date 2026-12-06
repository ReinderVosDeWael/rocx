"""Negative controls for the external deployment smoke's artifact checks."""

from io import BytesIO
from pathlib import Path
import tarfile
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

from tools import check_deployed_runtime as runtime


class ArtifactAuditTests(TestCase):
    def test_python_interpreter_link_and_support_binaries_match(self):
        for path in ("usr/bin/python3.15t", "usr/local/bin/uvx", "usr/bin/pypy3",
                     "usr/lib/x86_64-linux-gnu/libpython3.13.so.1.0", "usr/local/lib/pyo3-ffi.so",
                     "usr/local/lib/rocx/_native.abi3.so", "module.cpython-315-x86_64-linux-gnu.so",
                     "tmp/python3.15 (deleted)"):
            with self.subTest(path=path):
                self.assertTrue(runtime.forbidden_runtime(path))
        for path in ("usr/share/gcc/python/libstdcxx/v6/printers.py", "lib/libuv.so", "opt/rocx-editor/README.md"):
            with self.subTest(path=path):
                self.assertFalse(runtime.forbidden_runtime(path))

    def test_only_regular_nonexecutable_sparse_index_metadata_is_allowed_in_build_cache(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            record = root / "registry/index/index.crates.io-1949cf8c6b5b557f/.cache/py/o3/pyo3"
            record.parent.mkdir(parents=True)
            record.write_bytes(b"\x03\x02\x00\x00\x00etag: test\x000.30.1\x00{}")
            runtime.audit_cargo_cache(root)
            self.assertTrue(runtime.forbidden_runtime(record.name))  # No image/bundle exception.
            record.chmod(0o755)
            with self.assertRaisesRegex(ValueError, "cache: .*pyo3"):
                runtime.audit_cargo_cache(root)
            record.chmod(0o644)
            record.write_bytes(b"\x7fELF")
            with self.assertRaisesRegex(ValueError, "cache: .*pyo3"):
                runtime.audit_cargo_cache(root)
            record.write_bytes(b"\x03\x02\x00\x00\x00etag: test")
            for name in ("python3.15", "uv", "libpython3.15.so", "_native.abi3.so"):
                with self.subTest(name=name):
                    unexpected = record.with_name(name)
                    unexpected.write_bytes(b"\x03\x02\x00\x00\x00")
                    with self.assertRaisesRegex(ValueError, name):
                        runtime.audit_cargo_cache(root)
                    unexpected.unlink()
            target = root / "elsewhere"
            record.rename(target)
            record.symlink_to(target)
            with self.assertRaisesRegex(ValueError, "cache: .*pyo3"):
                runtime.audit_cargo_cache(root)

    def test_elf_audit_rejects_linked_library_dynamic_import_and_static_symbols(self):
        for line in (
            "(NEEDED) Shared library: [libpython3.15.so.1.0]",
            "0000000000000000 0 FUNC GLOBAL DEFAULT UND Py_IsInitialized",
            "00110230 FUNC LOCAL DEFAULT 16 _RNvXNtCsf0N7_4pyo3_11impl_",
        ):
            with self.subTest(line=line), patch.object(runtime.subprocess, "check_output", return_value=f"ELF Header:\n{line}"):
                with self.assertRaisesRegex(ValueError, "Python or PyO3 linkage"):
                    runtime.audit_editor_elf(Path("rocx-web"))

    def test_bundle_rejects_legacy_python_payload_and_unsafe_links(self):
        for name, member_type, message in (
            ("rocx-editor/tools/serve_editor_demo.py", tarfile.REGTYPE, "Python or LanguageTool"),
            ("rocx-editor/bin/python3", tarfile.REGTYPE, "Python or LanguageTool"),
            ("rocx-editor/tools/../../bad", tarfile.REGTYPE, "unexpected editor archive entry"),
            ("rocx-editor/escape", tarfile.SYMTYPE, "unexpected editor archive entry"),
        ):
            with self.subTest(name=name), TemporaryDirectory() as temp:
                archive = Path(temp) / "editor.tar"
                with tarfile.open(archive, "w") as output:
                    info = tarfile.TarInfo(name)
                    info.type = member_type
                    info.linkname = "/usr/bin/python3" if member_type == tarfile.SYMTYPE else ""
                    output.addfile(info, BytesIO())
                with self.assertRaisesRegex(ValueError, message):
                    runtime.unpack_editor(archive, Path(temp))
                self.assertEqual(list(Path(temp).iterdir()), [archive])
