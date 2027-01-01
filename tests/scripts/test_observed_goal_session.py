"""Regression coverage for the native observed-goal fixture catalog."""
import os
from pathlib import Path
import runpy
import stat
import sys
import tempfile
import unittest
from unittest.mock import patch


SUPPORT = Path(__file__).resolve().parents[2] / "crates/gateway-daemon/tests/support"


@unittest.skipUnless(sys.platform.startswith("linux"), "native Linux file modes")
class TestCatalogCopy(unittest.TestCase):
    def test_checkout_modes_do_not_leak_into_session(self):
        with patch.object(sys, "path", sys.path.copy()):
            copy_catalog = runpy.run_path(str(SUPPORT / "observed_goal_session.py"))["copy_test_catalog"]
        for directory_mode, file_mode in [(0o775, 0o644), (0o755, 0o664), (0o777, 0o666)]:
            with self.subTest(dirs=directory_mode, files=file_mode), tempfile.TemporaryDirectory() as root:
                source = Path(root) / "checkout"
                destination = Path(root) / "session"
                nested = source / "agents"
                nested.mkdir(parents=True)
                payload = b'{"id":"fixture"}\n'
                document = nested / "agent.json"
                document.write_bytes(payload)
                source.chmod(directory_mode)
                nested.chmod(directory_mode)
                document.chmod(file_mode)

                copy_catalog(source, destination)

                for tree, dirs, files in [(source, directory_mode, file_mode), (destination, 0o700, 0o600)]:
                    for directory in [tree, tree / "agents"]:
                        self.assertEqual(stat.S_IMODE(directory.stat().st_mode), dirs)
                    copied = tree / "agents/agent.json"
                    self.assertEqual(stat.S_IMODE(copied.stat().st_mode), files)
                    self.assertEqual(copied.read_bytes(), payload)
                self.assertFalse(os.path.samefile(document, destination / "agents/agent.json"))


if __name__ == "__main__":
    unittest.main()
