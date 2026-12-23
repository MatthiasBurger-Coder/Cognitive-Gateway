"""Exercise an opted-in installed ordinary hook using isolated synthetic conversations."""
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import runpy
import secrets
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
HOOK = ROOT / "scripts/codex_gateway_hook.py"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class InstalledFocus(unittest.TestCase):
    def setUp(self):
        self.sessions = {key: secrets.token_hex(16) for key in ("A", "B")}
        self.turns = {}

    def send(self, number, prompt, session="A"):
        turn = self.turns.setdefault(number, secrets.token_hex(16))
        event = dict(hook_event_name="UserPromptSubmit", session_id=self.sessions[session],
                     turn_id=turn, prompt=prompt)
        response = subprocess.run([sys.executable, "-I", str(HOOK)], cwd=ROOT,
                                  input=json.dumps(event), text=True, capture_output=True,
                                  timeout=25, check=True)
        output = json.loads(response.stdout)["hookSpecificOutput"]
        self.assertEqual(set(output), {"hookEventName", "additionalContext"})
        context = output["additionalContext"]
        self.assertNotIn(turn, context)
        self.assertNotIn(self.sessions[session], context)
        if "<cg-canonical-task>\n" in context:
            section = context.split("<cg-canonical-task>\n", 1)[1].split("\n</cg-canonical-task>", 1)[0]
            envelope = json.loads(section)
            self.assertEqual(set(envelope), {"version", "outcome"})
            self.assertEqual(envelope["version"], "1.0")
            outcome = envelope["outcome"]
            if outcome["status"] == "validated":
                self.assertEqual(set(outcome), {"status", "task"})
                task = outcome["task"]
                self.assertEqual(task["schema_version"], "1.0")
                return dict(status="validated", goal=task["goal"]["outcome"],
                            subject_kind=task["target"]["kind"], target=task["target"]["reference"]["id"],
                            restrictions=[value["role"] for value in task["inputs"]])
            self.assertEqual(set(outcome), {"status", "reason"})
            return outcome
        outline = json.JSONDecoder().raw_decode(context[context.index("{"):])[0]
        item = outline["interpretation"]
        self.assertIn(item["status"], ("clarification", "interpreted", "proposed", "unsupported"))
        self.assertFalse(set(item) - {"status", "goal", "intent", "reference",
                                      "subject_kind", "focus_target", "restrictions"})
        print(datetime.now(timezone.utc).isoformat(), session, number, item["status"],
              item.get("focus_target", "-"), item.get("restrictions", []), flush=True)
        return item

    def test_installed_ordinary(self):
        for n, (prompt, intent, reference) in enumerate([
                ("Wenn ich das hier eingebe, was kommt dann raus?", "question", "conversation"),
                ("Wie meinst du das?", "question", "conversation"),
                ("Mach das schneller.", "optimize", "conversation"),
                ("Implementiere #517.", "implement", "issue"),
                ("Warum funktioniert das nicht?", "analyze", "conversation"),
                ("Ohne Push!", "restriction", "current_task"),
                ("What do you mean by that?", "question", "conversation"),
                ("Why does this fail?", "analyze", "conversation"),
                ("Please implement #932.", "implement", "issue"),
                ("Without pushing.", "restriction", "current_task"),
                ("Without pushing?", "question", "unspecified"),
                ("Inspect invented.", "inspect", "unknown_target")]):
            with self.subTest(prompt=prompt):
                status = "interpreted" if reference == "unspecified" else "clarification"
                limits = ["no-push"] if intent == "restriction" else []
                self.assertEqual(self.send(n, prompt), dict(status=status, intent=intent,
                                 reference=reference, restrictions=limits))
        self.assertEqual(self.send(12, "Delete projection."),
                         {"status": "unsupported", "reason": "unsupported_intent"})

    def test_installed_turns(self):
        hook = runpy.run_path(str(HOOK))
        _, _, options = hook["launcher"]()
        directory = hook["installed_ordinary"](options, "Mach das schneller.")
        self.assertIsNotNone(directory)
        self.assertTrue(json.loads((directory / "enabled.json").read_bytes())["conversation_focus"])
        mapping = hook["select_mapping"](json.loads((directory / "admission.json").read_bytes()), options)
        pin = mapping["natural_language"]["ordinary_model"]["pin"]
        self.assertEqual(pin["id"], "qwen3-1.7b-ordinary-candidate-v1")
        print("hook", digest(HOOK), "helper", digest(directory / "cg-prompt"), "model", pin)
        source = "Analyze projection."
        de = "Mach das schneller, ohne Push!"
        en = "Make it faster without pushing."
        expected = dict(status="validated", goal="improve-performance", subject_kind="ARTIFACT",
                        target="projection", restrictions=["no-push"])
        self.assertEqual(self.send(1, source)["status"], "validated")
        self.assertEqual(self.send(2, en, "B")["status"], "clarification")
        self.assertEqual(self.send(3, de), expected)
        self.assertEqual(self.send(4, de)["status"], "clarification")
        self.assertEqual(self.send(5, source)["status"], "validated")
        self.assertEqual(self.send(6, en), expected)
        self.send(7, source)
        self.assertEqual(self.send(6, en), {"status": "rejected", "reason": "binding_mismatch"})
        self.send(8, source)
        self.send(9, "Prüfe plan ohne Push.")
        self.assertEqual(self.send(10, "Make it faster."), dict(expected, target="plan"))
        for n, prompt, intent in [(11, "Wie meinst du das?", "question"),
                                  (13, "Ohne Push!", "restriction"),
                                  (15, "Ohne Push?", "question"),
                                  (17, "ja", None)]:
            self.send(n, source)
            item = self.send(n + 1, prompt)
            self.assertNotIn(item["status"], ("proposed", "validated"))
            self.assertNotIn("target", item)
            if intent:
                self.assertEqual(item["intent"], intent)
                self.assertEqual(item["restrictions"], ["no-push"] if intent == "restriction" else [])

        for n, conflict, followup in [(19, "Analysiere projection und plan.", de),
                                      (23, "Analyze projection and plan.", en)]:
            with self.subTest(followup=followup):
                self.assertEqual(self.send(n, source)["status"], "validated")
                self.assertEqual(self.send(n + 1, followup, "B")["status"], "clarification")
                self.assertNotIn(self.send(n + 2, conflict)["status"], ("proposed", "validated"))
                self.assertEqual(self.send(n + 3, followup), dict(
                    status="clarification", intent="optimize", reference="conversation",
                    restrictions=["no-push"]))


if __name__ == "__main__":
    unittest.main()
