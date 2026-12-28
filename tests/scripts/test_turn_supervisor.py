"""Installed client, real Turns owner and independent text-only solver counter."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from client_activation import Drift, Launch, activate, install, pins
from turn_supervisor import evidence, supervise


class Turns(unittest.TestCase):
    client = "codex"

    def setUp(self):
        trial = tempfile.TemporaryDirectory()
        self.addCleanup(trial.cleanup)
        base = Path(trial.name).resolve()
        self.home = base / "state"
        self.home.mkdir(mode=0o700)
        self.project = base / "project"
        self.outside = base / "outside"
        self.outside.mkdir()
        self.git = Path(shutil.which("git")).resolve()
        subprocess.run([self.git, "init", "-q", self.project], check=True)
        self.change("first")
        binary = Path(os.environ["CG_EDIT_BIN"])
        suffix = ".exe" if os.name == "nt" else ""
        paths = dict(python=str(Path(sys.executable).resolve()),
                     client=str(Path(os.environ["CG_CODEX_CLI"]).resolve()),
                     engine=str(binary / ("cg-edit" + suffix)), turn_engine=str(binary / ("cg-turn" + suffix)))
        spec = dict(workspaces=[dict(path=str(self.project), scope="project", kind="gateway",
                                     enabled=True, trusted=True),
                                dict(path=str(self.outside), scope="session", kind="advisory",
                                     enabled=True, trusted=True)])
        self.launch = Launch(paths, pins(self.client, paths))
        install(self.home, self.client, spec, launch=self.launch)
        self.sequence = []
        self.reply = "hit"

    def change(self, name):
        subprocess.run([self.git, "-C", self.project, "switch", "-qc", name], check=True)
        subprocess.run([self.git, "-C", self.project, "-c", "user.name=Test", "-c",
                        "user.email=t@example.org", "commit", "-qm", "test", "--allow-empty"], check=True)

    def lookup(self, binding):
        self.sequence.append("read")
        if self.reply == "hit":
            return evidence(binding)
        return dict(status=self.reply, binding=binding)

    def solve(self, body):
        self.sequence.append("solve")
        self.body = json.dumps(body)
        return "Done"

    def test_questions_and_failures(self):
        with self.assertRaises(Drift):
            install(self.home, self.client, dict(workspaces=[], turn_engine=str(self.project / "cg-turn")),
                    launch=self.launch)
        with activate(self.home, self.client, self.project, launch=self.launch) as session, supervise(
                session, git=self.git, lookup=self.lookup) as owner:
            question = "Which revision?"
            one = owner.submit(question, self.solve)
            two = owner.submit(question, self.solve)
            self.assertNotEqual(one["binding"]["turn"], two["binding"]["turn"])
            self.assertEqual(one["binding"]["session"], two["binding"]["session"])
            self.assertEqual(self.sequence, ["read", "solve"] * 2)
            self.change("second")
            refreshed = owner.submit("é" * 4096, self.solve)
            self.assertNotIn(one["evidence"][0], self.body)
            self.assertIn(refreshed["evidence"][0], self.body)
            self.sequence.clear()
            for prompt, reason in [("CG: inspect", "inspection"), ("é" * 4096 + "x", "input_limit")]:
                with self.assertRaisesRegex(Drift, reason):
                    owner.submit(prompt, self.solve)
            self.assertEqual(self.sequence, [])
            for status, reason in [("optional_unavailable", "unavailable"), ("dispatch_failed", "dispatch_failed")]:
                self.reply = status
                with self.assertRaisesRegex(Drift, reason):
                    owner.submit(question, self.solve)
                self.assertEqual(owner.launcher_exit, 2)
            self.assertEqual(self.sequence, ["read", "read"])
            self.reply = "no_match"
            self.assertEqual(owner.submit(question, self.solve)["status"], "no_match")
            self.assertNotIn("advisory", self.body)
            self.sequence.clear()
            registration = session.home / "hooks.json"
            run = subprocess.run

            def remove_before_start(args, **kwargs):
                if "exec" in args:
                    registration.unlink()
                return run(args, **kwargs)

            with patch.object(subprocess, "run", side_effect=remove_before_start):
                with self.assertRaisesRegex(Drift, "missing_callback"):
                    owner.submit(question, self.solve)
            self.assertIsNone(owner.launcher_exit)
            with self.assertRaisesRegex(Drift, "registration_drift"):
                owner.submit(question, self.solve)
            self.assertFalse(self.sequence)
            self.assertIsNone(owner.launcher_exit)

    def test_session_and_visible_loss(self):
        with activate(self.home, self.client, self.outside, launch=self.launch) as session, supervise(
                session, lookup=self.lookup, notify=lambda: self.sequence.append("warning")) as owner:
            hit = owner.submit("Where am I?", self.solve)
            self.assertEqual(hit["binding"]["scope"], {"scope": "session"})
            self.assertIn("session-scope", self.body)
            self.reply = "optional_unavailable"
            owner.submit("Where am I?", self.solve)
            self.assertEqual(self.sequence, ["read", "solve", "read", "warning", "solve"])
            self.assertNotIn("session-scope", self.body)


if __name__ == "__main__":
    unittest.main()
