"""Linux host transport must distinguish CLI failure from a Gateway verdict."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]


class LinuxTransport(unittest.TestCase):
    def setUp(self):
        directory = self.enterContext(tempfile.TemporaryDirectory())
        cli = Path(directory) / "docker"
        cli.write_text('#!/bin/sh\nprintf "%s\\n" "$RECORD" >&2\nprintf "%s" "$RESPONSE"\nexit "$CODE"\n')
        cli.chmod(0o700)
        self.env = dict(os.environ, PATH=directory + ":" + os.environ["PATH"],
                        CG_HOST_ROOT=str(ROOT), CG_DESKTOP_ID="test-project")

    def launch(self, *args, record="", code=0, response=""):
        return subprocess.run(["bash", ROOT / "operations/desktop/desktop.sh", *args],
                              env=dict(self.env, RECORD=record, CODE=str(code), RESPONSE=response),
                              input="", text=True, capture_output=True, timeout=6)

    def test_hook_requires_clean_success_receipt(self):
        ok = json.dumps(dict(stage="hook", elapsed_ms=11, status=0))
        for event in ("UserPromptSubmit", "PreToolUse"):
            args = ("hook", "test-project", "unix:///run/docker.sock", event)
            self.assertEqual(self.launch(*args, record=ok).returncode, 0)
            for record, code in [("", 0), (ok, 1), (ok, 124), ("private", 127),
                                 (ok + "\n" + ok, 0), ("bad\n" + ok, 0)]:
                result = self.launch(*args, record=record, code=code)
                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, "")
                self.assertNotIn("private", result.stderr)

    def test_hook_response_can_follow_stderr_receipt(self):
        receipt = json.dumps(dict(stage="hook", elapsed_ms=8, status=0))
        body = json.dumps({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit"}})
        args = ("hook", "test-project", "unix:///run/docker.sock")
        result = self.launch(*args, "UserPromptSubmit", record=receipt, response=body)
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stdout, body + "\n")
        for event, response in [("PreToolUse", body), ("UserPromptSubmit", "bad")]:
            result = self.launch(*args, event, record=receipt, response=response)
            self.assertEqual(result.returncode, 2)
            self.assertEqual(result.stdout, "")

    def test_stage_and_exit_must_agree(self):
        for stage, status in [("test", 0), ("test", 1), ("plan", 2),
                              ("database", 2), ("admission", 2)]:
            record = json.dumps(dict(stage=stage, elapsed_ms=1, status=status))
            result = self.launch("verify", record=record, code=status)
            self.assertEqual(result.returncode, status)
            self.assertEqual(json.loads(result.stderr)["stage"], stage)
        failure = json.dumps(dict(stage="test", elapsed_ms=1, status=1))
        for record, code in [("private", 1), ("", 0), (failure, 0),
                             (failure + "\n" + failure, 1), ('{"stage":', 1)]:
            result = self.launch("verify", record=record, code=code)
            self.assertEqual(result.returncode, 2)
            self.assertEqual(json.loads(result.stderr)["stage"], "startup")
            self.assertNotIn("private", result.stderr)


if __name__ == "__main__":
    unittest.main()
