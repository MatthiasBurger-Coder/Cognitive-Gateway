"""Observe the installed Git alias as an external host, without a CG sink."""

import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[2]
SENTINEL = "PRIVATE_540"


class HookSupervisorTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix=SENTINEL)
        self.addCleanup(temp.cleanup)
        self.repo = Path(temp.name)
        self.env = dict(os.environ, CG_MODEL_TOKEN_FILE=SENTINEL)
        for key in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
            self.env.pop(key, None)
        subprocess.run(["git", "init", "-q"], cwd=self.repo, env=self.env, check=True)
        self.scripts = self.repo / "scripts"
        self.scripts.mkdir()
        self.dispatcher = self.scripts / "codex_gateway_hook.py"
        self.launcher = self.scripts / "codex_hook_supervisor.sh"
        self.supervisor = self.scripts / "codex_hook_supervisor.py"
        for path in (self.launcher, self.supervisor):
            shutil.copyfile(ROOT / "scripts" / path.name, path)
        self.hooks = json.loads((ROOT / ".codex/hooks.json").read_bytes())["hooks"]

    def invoke(self, name, expected, prompt=SENTINEL, *, powershell=False):
        registration = self.hooks[name][0]["hooks"][0]
        event = dict(hook_event_name=name, session_id=SENTINEL, turn_id="test", prompt=prompt)
        command = registration["command"]
        if powershell:
            command = ["pwsh", "-NoProfile", "-NonInteractive", "-Command", command]
        result = subprocess.run(
            command, cwd=self.scripts, shell=not powershell, timeout=registration["timeout"],
            capture_output=True, input=json.dumps(event), text=True,
            env=self.env,
        )
        self.assertEqual(expected, result.returncode, result.stderr)
        self.assertNotIn(SENTINEL, result.stdout + result.stderr)
        if expected == 2:
            self.assertEqual("", result.stdout)
            self.assertEqual(1, len(result.stderr.splitlines()), result.stderr)
            self.assertLess(len(result.stderr), 180)
            self.assertIn(f"cg_hook_v1 event={name} ", result.stderr)
            self.assertIn("correlation=unavailable evidence=incomplete", result.stderr)
        else:
            self.assertEqual("", result.stderr)
        return result

    @unittest.skipUnless(shutil.which("pwsh"), "requires PowerShell 7")
    def test_powershell_preserves_block_and_success(self):
        for name in self.hooks:
            with self.subTest(name=name):
                self.dispatcher.write_text("print('PRIVATE_540'); raise SystemExit(2)")
                failure = self.invoke(name, 2, powershell=True)
                self.assertIn("stage=dispatch reason=exit exit=2 ", failure.stderr)
                self.dispatcher.write_text("print('{}')")
                self.assertEqual({}, json.loads(self.invoke(name, 0, powershell=True).stdout))

    def test_isolated_failures_before_marker(self):
        for name in self.hooks:
            for code, reason in (
                ("<<<<<<< " + SENTINEL, "syntax exit=1"),
                ("import sys; print('PRIVATE_540'); sys.exit(124)", "exit exit=124"),
                ("import sys; print('PRIVATE_540', file=sys.stderr); print('broken')",
                 "invalid_reply exit=0"),
            ):
                with self.subTest(name=name, reason=reason):
                    self.dispatcher.write_text(code)
                    result = self.invoke(name, 2, "CG: " + SENTINEL)
                    self.assertIn("stage=dispatch reason=" + reason, result.stderr)
                    self.assertFalse((self.repo / "target").exists())

    def test_missing_interpreter(self):
        source = self.launcher.read_text()
        self.launcher.write_text(source.replace("py.exe", "absent540").replace("python3", "absent540"),
                                 newline="\n")
        for name in self.hooks:
            self.assertIn("reason=missing_interpreter exit=unknown", self.invoke(name, 2).stderr)

    def test_supervisor_itself_does_not_parse(self):
        self.supervisor.write_text("<<<<<<< " + SENTINEL)
        for name in self.hooks:
            self.assertIn("stage=bootstrap reason=supervisor_failed exit=1", self.invoke(name, 2).stderr)

    @unittest.skipUnless(os.name == "posix", "external process group observer")
    def test_interrupted_host_has_no_receipt(self):
        self.dispatcher.write_text("from pathlib import Path; import time; Path('ready').touch(); time.sleep(1)")
        command = self.hooks["PreToolUse"][0]["hooks"][0]["command"]
        with subprocess.Popen(
            command, shell=True, cwd=self.repo, env=self.env, start_new_session=True,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        ) as host:
            deadline = time.monotonic() + 4
            while not (self.repo / "ready").exists() and time.monotonic() < deadline:
                time.sleep(0.01)
            os.killpg(host.pid, signal.SIGKILL)
            self.assertEqual((b"", b""), host.communicate(timeout=2))
            self.assertTrue((self.repo / "ready").exists())
            self.assertEqual(-signal.SIGKILL, host.returncode)
            self.assertFalse((self.repo / "target").exists())

    def test_inner_deadline(self):
        source = self.supervisor.read_text()
        self.supervisor.write_text(source.replace("LIMITS[event]", "0.5"))
        self.dispatcher.write_text("import time; print('PRIVATE_540', flush=True); time.sleep(20)")
        for name in self.hooks:
            self.assertIn("reason=timeout exit=unknown", self.invoke(name, 2).stderr)

    def test_repair_and_unavailable_optional_lookup(self):
        for name in self.hooks:
            self.assertIn("reason=missing_dispatcher", self.invoke(name, 2).stderr)
        shutil.copyfile(ROOT / "scripts" / self.dispatcher.name, self.dispatcher)
        ordinary = self.invoke("UserPromptSubmit", 0)
        self.assertNotIn("approved", ordinary.stdout)
        self.assertEqual("", self.invoke("PreToolUse", 0).stdout)
        self.invoke("UserPromptSubmit", 2, "CG: " + SENTINEL)
        self.invoke("PreToolUse", 2)
        self.assertTrue(any((self.repo / "target/codex-gateway").iterdir()))


if __name__ == "__main__":
    unittest.main()
