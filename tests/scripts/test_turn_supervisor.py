"""Installed client, real Turns owner and independent text-only solver counter."""
from contextlib import redirect_stderr
import io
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
from turn_supervisor import BLOCKED_READ_PROBE, evidence, supervise


class Turns(unittest.TestCase):
    client = os.environ.get("CG_ACTIVATION_CLIENT", "codex")

    def setUp(self):
        trial = tempfile.TemporaryDirectory()
        self.addCleanup(trial.cleanup)
        base = Path(trial.name).resolve()
        self.home = base / "state"
        self.home.mkdir(mode=0o700)
        self.project = base / "project"
        self.outside = base / "outside"
        self.outside.mkdir()
        self.disabled = base / "disabled"
        self.disabled.mkdir()
        self.git = Path(shutil.which("git")).resolve()
        subprocess.run([self.git, "init", "-q", self.project], check=True)
        self.change("first")
        binary = Path(os.environ["CG_EDIT_BIN"])
        suffix = ".exe" if os.name == "nt" else ""
        paths = dict(python=str(Path(sys.executable).resolve()),
                     client=str(Path(os.environ[f"CG_{self.client.upper()}_CLI"]).resolve()),
                     engine=str(binary / ("cg-edit" + suffix)), turn_engine=str(binary / ("cg-turn" + suffix)))
        spec = dict(workspaces=[dict(path=str(self.project), scope="project", kind="gateway",
                                     enabled=True, trusted=True),
                                dict(path=str(self.outside), scope="session", kind="advisory",
                                     enabled=True, trusted=True),
                                dict(path=str(self.disabled), scope="session", kind="advisory",
                                     enabled=False, trusted=True)])
        if self.client == "pi":
            paths["node"] = str(Path(os.environ["CG_NODE"]).resolve())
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
            registration = session.root / "activation_pi.ts" if self.client == "pi" else session.home / "hooks.json"
            run = subprocess.run

            def remove_before_start(args, **kwargs):
                if "exec" in args:
                    registration.unlink()
                elif "-p" in args and "-e" in args:
                    index = args.index("-e")
                    del args[index:index + 2]
                return run(args, **kwargs)

            with patch.object(subprocess, "run", side_effect=remove_before_start):
                with self.assertRaisesRegex(Drift, "missing_callback"):
                    owner.submit(question, self.solve)
            self.assertIsNone(owner.launcher_exit)
            if self.client == "pi":
                registration.unlink()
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

    @unittest.skipUnless(client == "pi", "Pi RPC")
    def test_interactive_queue_and_tool(self):
        requests = []

        def solve(body):
            requests.append(body["messages"])
            self.solve(body)
            return BLOCKED_READ_PROBE if len(requests) == 1 else "Done"

        with activate(self.home, self.client, self.project, launch=self.launch) as session, supervise(
                session, git=self.git, lookup=self.lookup) as owner:
            first, queued = owner.interactive("First?", "Next?", solve)
            printed = owner.submit("Next?", solve)
            self.assertEqual(self.sequence, ["read", "solve", "solve", "read", "solve", "read", "solve"])
            self.assertEqual(len({t["binding"]["turn"] for t in (first, queued, printed)}), 3)
            self.assertEqual([m[-1]["role"] for m in requests], ["user", "tool", "user", "user"])
            self.assertIn("Tool read not found", requests[1][-1]["content"])
            self.assertNotIn(first["binding"]["turn"], json.dumps(requests[2]))
            (session.root / "activation_pi.ts").unlink()
            with self.assertRaisesRegex(Drift, "registration_drift"):
                owner.submit("After removal?", solve)
            self.assertEqual(len(requests), 4)

    @unittest.skipUnless(client == "codex", "Managed Codex terminal")
    def test_terminal_summary(self):
        display = io.StringIO()
        with redirect_stderr(display), activate(
                self.home, self.client, self.project, launch=self.launch) as session, supervise(
                session, git=self.git, lookup=self.lookup) as owner:
            prompt = "Private question"
            receipt = owner.submit(prompt, self.solve)
            self.assertNotIn("CG |", self.body)
            with self.assertRaisesRegex(Drift, "retry"):
                owner.submit(prompt, self.solve, turn_id=receipt["binding"]["turn"])
            self.assertEqual(self.sequence, ["read", "solve"])
            self.reply = "no_match"
            owner.submit(prompt, self.solve)
            for status, reason in [("denied", "denied"), ("optional_unavailable", "unavailable")]:
                self.reply = status
                with self.assertRaisesRegex(Drift, reason):
                    owner.submit(prompt, self.solve)
        self.assertEqual(self.sequence, ["read", "solve"] * 2 + ["read", "read"])
        self.assertEqual(display.getvalue().splitlines(), [
            "CG | Project facts delivered: 1. No suggestions reported.",
            "CG | Lookup complete. No match.",
            "CG | Access denied. Stopped.",
            "CG | Required lookup unavailable. Stopped.",
        ])
        display = io.StringIO()
        with redirect_stderr(display), activate(
                self.home, self.client, self.outside, launch=self.launch) as session, supervise(
                session, lookup=self.lookup, show_summary=False) as owner:
            self.reply = "hit"
            owner.submit(prompt, self.solve)
            self.assertEqual(display.getvalue(), "")
            self.reply = "optional_unavailable"
            owner.submit(prompt, self.solve)
        self.assertEqual(display.getvalue().splitlines(), [
            "CG optional lookup unavailable. Continuing unassisted."])

    def test_workspace_switch_and_opt_out(self):
        with activate(self.home, self.client, self.project, launch=self.launch) as session, supervise(
                session, git=self.git, lookup=self.lookup) as owner:
            project = owner.submit("What is known?", self.solve)
        with activate(self.home, self.client, self.outside, launch=self.launch) as session, supervise(
                session, lookup=self.lookup) as owner:
            outside = owner.submit("What is known?", self.solve)
            self.assertNotEqual(project["binding"]["session"], outside["binding"]["session"])
            self.assertNotIn(project["evidence"][0], self.body)
            self.assertIn("session-scope", self.body)
        with patch.object(subprocess, "run", wraps=subprocess.run) as calls, self.assertRaisesRegex(Drift, "disabled"):
            with activate(self.home, self.client, self.disabled, launch=self.launch):
                self.fail("opted-out workspace activated")
        # Windows still checks the private home's ACL before reading policy.
        self.assertFalse(any(call.args[0][0] == session.command[0] for call in calls.call_args_list))
        self.assertEqual(self.sequence, ["read", "solve"] * 2)


if __name__ == "__main__":
    unittest.main()
