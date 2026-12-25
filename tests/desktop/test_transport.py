"""Focused tests of the deployment decision boundary, without Docker."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock

ROOT = Path(__file__).resolve().parents[2]


def module(path):
    spec = importlib.util.spec_from_file_location(path.stem, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


entry = module(ROOT / "operations/desktop/entry.py")
gateway = module(ROOT / "scripts/codex_gateway_hook.py")


class Decisions(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.database = Path(directory.name) / "decisions.db"
        self.gateway = Mock(TRIGGER=gateway.TRIGGER)
        self.event = dict(session_id="a", turn_id="1", cwd=r"D:\cg\crates")

    def send(self, prompt=None, root=r"D:\cg", deadline=1e12, head="A", instance="one", **kwargs):
        kind = "PreToolUse" if prompt is None else "UserPromptSubmit"
        payload = dict(self.event, hook_event_name=kind, prompt=prompt)
        entry.decide({**payload, **kwargs}, kind, root, self.database, self.gateway,
                     deadline, revision_id=head, instance=instance)

    def test_restored_volume_only_retains_denials(self):
        self.send("hello")
        self.send()
        self.assertRaises(ValueError, self.send, instance="two")
        self.assertRaises(ValueError, self.send, "hello", instance="two")
        self.send("hello", instance="two", turn_id="fresh")
        self.send(instance="two", turn_id="fresh")

    def test_deadlines_and_rollback(self):
        self.send("hello")
        self.assertRaises(ValueError, self.send, deadline=1)
        self.assertRaises(ValueError, self.send, head="B")
        self.assertRaises(ValueError, self.send, "CG: unknown", deadline=1, head="B", turn_id="2")
        self.assertRaises(ValueError, self.send)

    def test_late_completion_cannot_overwrite_replay_denial(self):
        def replay(*args, **kwargs):
            self.assertRaises(ValueError, self.send, "CG: denied")
        self.gateway.handle.side_effect = replay
        self.assertRaises(ValueError, self.send, "hello")
        self.assertRaises(ValueError, self.send)

    def test_isolation_and_stale_turn(self):
        self.assertRaises(ValueError, self.send)
        self.send("ordinary")
        self.send()
        self.assertRaises(ValueError, self.send, session_id="b")
        self.assertRaises(ValueError, self.send, root=r"D:\other", cwd=r"D:\other")
        self.send("hello", session_id="b")
        self.send("CG: inspect workspace dependencies", turn_id="2")
        self.assertRaises(ValueError, self.send)
        self.assertRaises(ValueError, self.send, turn_id="2")
        self.send(session_id="b")

    def test_denial_and_replay(self):
        self.gateway.handle.side_effect = ValueError()
        self.assertRaises(ValueError, self.send, "CG: unknown")
        self.gateway.handle.side_effect = None
        self.assertRaises(ValueError, self.send, "ordinary")
        self.assertRaises(ValueError, self.send)
        self.send("ordinary", turn_id="2")
        self.assertRaises(ValueError, self.send, "CG: denied", turn_id="2")
        self.assertRaises(ValueError, self.send, turn_id="2")

    def test_malformed_timeout_and_loss(self):
        for event in (dict(session_id=""), dict(turn_id=None), dict(cwd=r"D:\cg2"),
                      dict(cwd=r"D:\cg\..\other"), dict(hook_event_name="Other")):
            self.assertRaises(ValueError, self.send, "ordinary", **event)
        self.assertRaises(ValueError, self.send, "ordinary", deadline=1)
        self.assertRaises(ValueError, self.send)
        self.send("hello", turn_id="2")
        self.database.unlink()
        self.assertRaises(ValueError, self.send, turn_id="2")
