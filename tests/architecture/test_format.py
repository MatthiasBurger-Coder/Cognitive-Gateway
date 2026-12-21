"""HARD-15 regression checks using disposable Git indexes and worktrees."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
CHECK = ROOT / "tests/scripts/check-format.py"


class Formatting(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.repo = Path(directory.name)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.git("init", "-q")
        (self.repo / ".gitattributes").write_bytes((ROOT / ".gitattributes").read_bytes())
        self.git("add", ".gitattributes")
        self.git("-c", "user.name=test", "-c", "user.email=test@example.org",
                 "commit", "-qm", "base", "--no-verify", "--no-gpg-sign")

    def git(self, *args, data=None):
        return subprocess.check_output(["git", *args], cwd=self.repo, env=self.env, input=data)

    def check(self, *args, error=None):
        result = subprocess.run([sys.executable, str(CHECK), *args], cwd=self.repo,
                                env=self.env, capture_output=True, text=True)
        output = result.stdout + result.stderr
        self.assertEqual(result.returncode, int(error is not None), output)
        if error:
            self.assertIn(error, output)

    def test_checkout_and_binary_preservation(self):
        for setting in ("true", "input", "false"):
            with self.subTest(autocrlf=setting):
                self.git("config", "core.autocrlf", setting)
                script = self.repo / "example.ps1"
                image = self.repo / "example.png"
                script.write_bytes(b"one\r\ntwo\n")
                image.write_bytes(b"\0\r\n")
                self.git("-c", "core.safecrlf=false", "add", ".")
                script.unlink()
                image.unlink()
                self.git("checkout-index", "-af")
                self.assertEqual(script.read_bytes(), b"one\ntwo\n")
                self.assertEqual(image.read_bytes(), b"\0\r\n")
                self.check("--base", "HEAD")

    def test_mixed_index_hidden_by_clean_worktree(self):
        path = "two words.md"
        oid = self.git("hash-object", "-w", "--stdin", data=b"a\r\nb\n").decode().strip()
        self.git("update-index", "--add", "--cacheinfo", "100644", oid, path)
        (self.repo / path).write_bytes(b"a\nb\n")
        self.check(error="staged text must use LF")
        self.check("--base", "HEAD", error="staged text must use LF")

    def test_whitespace_and_deletion(self):
        (self.repo / "note.md").write_bytes(b"extra \n")
        self.git("add", "note.md")
        self.check(error="trailing whitespace")
        self.git("rm", "-qf", "note.md")
        self.git("rm", "-q", ".gitattributes")
        self.check()

    def test_rustfmt_reads_index(self):
        source = self.repo / "main.rs"
        source.write_bytes(b"fn main(){}\n")
        self.git("add", "main.rs")
        source.write_bytes(b"fn main() {}\n")
        self.check(error="rustfmt failed")
        self.git("add", "main.rs")
        self.check()


if __name__ == "__main__":
    unittest.main()
