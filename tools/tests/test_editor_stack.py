"""Exercise editor stack orchestration without running Java or a remote service."""

import contextlib
import io
import os
import signal
import subprocess
import sys
import unittest
from unittest.mock import patch

from tools import run_editor_stack as stack


@unittest.skipUnless(os.name == "posix", "the editor launcher uses POSIX process groups")
class EditorStackTests(unittest.TestCase):
    def setUp(self):
        self.stdout = self.enterContext(contextlib.redirect_stdout(io.StringIO()))
        self.stderr = self.enterContext(contextlib.redirect_stderr(io.StringIO()))
        self.popen = subprocess.Popen

    def stand_in(self, code, **kwargs):
        child = self.popen([sys.executable, "-c", code], **kwargs)

        def reap():
            if child.poll() is None:
                child.kill()
            child.wait(timeout=5)

        self.addCleanup(reap)
        return child

    def ready_stand_in(self, setup, **kwargs):
        child = self.stand_in(
            f"import signal, time; {setup}; print('ready', flush=True); time.sleep(60)",
            stdout=subprocess.PIPE,
            **kwargs,
        )
        with child.stdout:
            self.assertEqual(child.stdout.readline(), b"ready\n")
        return child

    def test_external_override_launches_only_editor_with_the_same_python_and_url(self):
        url = "http://127.0.0.1:1"

        def replace_editor(command, **kwargs):
            self.assertEqual(
                command, [sys.executable, str(stack.TOOLS / "serve_editor_demo.py"), "--port", "9123"]
            )
            self.assertEqual(kwargs["env"][stack.LANGUAGE_URL], url)
            self.assertTrue(kwargs["start_new_session"])
            return self.stand_in("raise SystemExit(0)", **kwargs)

        with patch.object(stack.subprocess, "Popen", side_effect=replace_editor) as launch:
            with patch.object(stack, "free_port") as allocate:
                self.assertEqual(stack.supervise(9123, 0, {stack.LANGUAGE_URL: url}), 0)
        launch.assert_called_once()
        allocate.assert_not_called()
        self.assertIn("override (not managed or probed)", self.stdout.getvalue())

    def test_editor_startup_error_cleans_up_local_language_tool(self):
        language = None

        def replace_children(command, **kwargs):
            nonlocal language
            self.assertEqual(kwargs["env"][stack.LANGUAGE_URL], "http://127.0.0.1:9124")
            if command[1].endswith("languagetool_runtime.py"):
                self.assertEqual(command[2:], ["serve", "--port", "9124"])
                language = self.stand_in("import time; time.sleep(60)", **kwargs)
                return language
            raise OSError("editor spawn failed")

        with patch.object(stack.subprocess, "Popen", side_effect=replace_children):
            self.assertEqual(stack.supervise(9123, 9124, {}), 1)
        self.assertIsNotNone(language)
        self.assertEqual(language.returncode, -signal.SIGTERM)
        self.assertIn("editor spawn failed", self.stderr.getvalue())

    def test_language_tool_spawn_error_does_not_prevent_editing(self):
        urls = []

        def replace_children(command, **kwargs):
            url = kwargs["env"][stack.LANGUAGE_URL]
            urls.append(url)
            if command[1].endswith("languagetool_runtime.py"):
                self.assertEqual(command[2:4], ["serve", "--port"])
                self.assertTrue(0 < int(command[4]) <= 65535)
                self.assertNotEqual(command[4], "9123")
                self.assertEqual(url, f"http://127.0.0.1:{command[4]}")
                raise OSError("LanguageTool spawn failed")
            return self.stand_in("raise SystemExit(0)", **kwargs)

        with patch.object(stack.subprocess, "Popen", side_effect=replace_children):
            self.assertEqual(stack.supervise(9123, 0, {}), 0)
        language_url, editor_url = urls
        self.assertEqual(language_url, editor_url)
        self.assertIn("editing is still available", self.stderr.getvalue())

    def test_language_tool_exit_does_not_stop_the_editor(self):
        def replace_children(command, **kwargs):
            if command[1].endswith("languagetool_runtime.py"):
                child = self.stand_in("raise SystemExit(7)", **kwargs)
                child.wait(timeout=5)
                return child
            return self.stand_in("raise SystemExit(0)", **kwargs)

        with patch.object(stack.subprocess, "Popen", side_effect=replace_children) as launch:
            self.assertEqual(stack.supervise(9123, 9124, {}), 0)
        self.assertEqual(launch.call_count, 2)
        self.assertIn("local service exited (status 7); editing remains available", self.stderr.getvalue())

    def test_signal_during_spawn_is_forwarded_to_both_registered_groups(self):
        for signum in (signal.SIGINT, signal.SIGTERM):
            with self.subTest(signum=signum):
                children = []
                original = signal.getsignal(signum)

                def replace_children(command, **kwargs):
                    child = self.ready_stand_in("signal.signal(signal.SIGINT, signal.SIG_DFL)", **kwargs)
                    children.append(child)
                    if command[1].endswith("serve_editor_demo.py"):
                        handler = signal.getsignal(signum)
                        self.assertIsNot(handler, original)
                        handler(signum, None)
                    return child

                with patch.object(stack.subprocess, "Popen", side_effect=replace_children):
                    self.assertEqual(stack.supervise(9123, 9124, {}), 128 + signum)
                self.assertEqual([child.returncode for child in children], [-signum, -signum])
                self.assertIs(signal.getsignal(signum), original)

    def test_shutdown_kills_and_reaps_unresponsive_child(self):
        child = self.ready_stand_in(
            "signal.signal(signal.SIGTERM, signal.SIG_IGN)",
            start_new_session=True,
        )
        with patch.object(stack, "SHUTDOWN_TIMEOUT", 0):
            stack.stop_children([child], signal.SIGTERM)
        self.assertEqual(child.returncode, -signal.SIGKILL)


if __name__ == "__main__":
    unittest.main()
