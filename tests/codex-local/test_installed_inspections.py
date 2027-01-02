"""Opt-in exercise of the registered project commands and actual local CG host."""

import importlib.util
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
import uuid
from unittest.mock import patch

from test_gateway_hook import ROOT, hook


class InspectionGeneration(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(hook, "ROOT", root))
        spec = importlib.util.spec_from_file_location(
            "inspections", ROOT / "scripts/install_codex_inspections.py")
        self.installer = importlib.util.module_from_spec(spec)
        with patch.dict(sys.modules, codex_gateway_hook=hook):
            spec.loader.exec_module(self.installer)
        self.base = root / "admission.json"
        mapping = dict(repository=str(root), principal="me", session_id="s",
                       scope=dict(project_id="p", workspace_id="w", binding_id="b"))
        self.base.write_text(json.dumps(dict(mappings=[mapping])))
        self.options = {"--admission": str(self.base), "--project": "p", "--workspace": "w",
                        "--binding": "b", "--session": "s", "--principal": "me"}
        self.enterContext(patch.object(hook, "launcher", return_value=(root / "cg", [], self.options)))
        self.enterContext(patch.object(self.installer, "catalog_snapshot", return_value=root))
        self.enterContext(patch.object(self.installer, "build", return_value={"dummy": True}))
        self.verify = self.enterContext(patch.object(hook, "authorize"))

    def select(self, route=hook.DEFAULT):
        return hook.inspection_profile(self.options, route)

    def test_other_revision_without_pointer_ignores_noise_and_redirects(self):
        self.installer.main()
        old = self.select()
        dest = hook.profile_root(self.options)
        hook.inspection_pointer(dest).unlink()
        self.base.write_text(self.base.read_text() + " ")
        with self.assertRaisesRegex(hook.Blocked, "another revision present"):
            self.select()
        old.parent.rename(self.base.parent / "moved")
        old.parent.symlink_to(self.base.parent / "moved")
        (dest / "unrelated.json").write_text("{}")
        with self.assertRaisesRegex(hook.Blocked, "no active installation"):
            self.select()
        (dest / old.name).write_text("{}")
        with self.assertRaisesRegex(hook.Blocked, "another revision present"):
            self.select()

    def test_operator_dedup_survives_restart_and_clears_after_complete_recovery(self):
        directory = self.base.parent / "diagnostics"
        directory.mkdir(mode=0o700)
        messages = []

        def check():
            diagnose = runpy.run_path(str(ROOT / "scripts/diagnose_codex_inspections.py"))["diagnose"]
            return diagnose(vars(hook), self.options, hook.DEFAULT, directory, messages.append)

        self.installer.main()
        path = self.select(hook.ROUTES["prüfplan"])
        original = path.read_bytes()
        path.unlink()
        for _ in range(2):
            with self.assertRaisesRegex(hook.Blocked, "missing quality.verification-planning"):
                self.select()
        self.assertEqual(list(directory.iterdir()), [])
        self.assertEqual([check(), check()], [2, 2])
        self.assertEqual(len(messages), 1)
        path.write_text("raw-secret")
        path.chmod(0o600)
        self.assertEqual(check(), 2)
        path.unlink()
        self.assertEqual(check(), 2)
        self.assertEqual(len(messages), 2)
        state, = directory.iterdir()
        self.assertEqual(state.stat().st_mode & 0o777, 0o600)
        self.assertNotIn("raw-secret", str(messages) + state.read_text())
        self.assertNotIn(str(directory.parent), str(messages))
        path.write_bytes(original)
        path.chmod(0o600)
        self.assertEqual([check(), check()], [0, 0])
        self.assertFalse(state.exists())
        self.assertEqual(len(messages), 3)
        path.unlink()
        self.assertEqual(check(), 2)
        self.assertEqual(messages[-1], messages[0])
        state.unlink()
        state.symlink_to(self.base)
        before = self.base.read_bytes()
        with self.assertRaises(hook.Blocked):
            check()
        self.assertEqual(self.base.read_bytes(), before)

    def test_partial_set_denies_every_route_and_rebuilds(self):
        with self.assertRaisesRegex(hook.Blocked, "no active installation"):
            self.select()
        self.installer.main()
        self.assertEqual(self.verify.call_count, 7)
        path = self.select()
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        path.unlink()
        for route in hook.ROUTES.values():
            with self.assertRaisesRegex(hook.Blocked, "missing " + hook.DEFAULT.capability):
                self.select(route)
        self.installer.main()
        self.assertNotEqual(path, self.select())

    def test_changed_inputs_and_malformed_admission(self):
        self.installer.main()
        original = self.base.read_text()
        self.base.write_text(original + " ")
        with self.assertRaisesRegex(hook.Blocked, "different revision"):
            self.select()
        self.base.write_text("invalid")
        with self.assertRaisesRegex(hook.Blocked, "invalid inputs"):
            self.select()
        self.base.write_text(original)
        self.select()
        skill = self.base.parent / "catalog/skills/a.json"
        skill.parent.mkdir(parents=True)
        skill.write_text("{}")
        with self.assertRaisesRegex(hook.Blocked, "different revision"):
            self.select()

    def test_modified_candidate_cannot_replace_verified_set(self):
        self.installer.main()
        path = self.select()
        self.verify.side_effect = lambda name, route, candidate: candidate.write_text("changed")
        with self.assertRaisesRegex(hook.Blocked, "Staged inspection profile changed"):
            self.installer.main()
        self.assertEqual(self.select(), path)

    def test_two_installers_cannot_overlap(self):
        def contend(*args):
            with self.assertRaises(BlockingIOError):
                self.installer.main()
        self.verify.side_effect = contend
        self.installer.main()
        self.assertEqual(self.verify.call_count, 7)
        self.select()

    def test_interruption_and_revocation_during_verification(self):
        self.installer.main()
        path = self.select()
        with patch("os.replace", side_effect=OSError), self.assertRaises(OSError):
            self.installer.main()
        self.assertEqual(path, self.select())
        self.verify.side_effect = lambda *a: path.unlink(missing_ok=True)
        with self.assertRaisesRegex(hook.Blocked, "Review again"):
            self.installer.main()
        with self.assertRaisesRegex(hook.Blocked, "missing "):
            self.select()


@unittest.skipUnless(
    os.environ.get("CG_TEST_INSTALLED_INSPECTIONS") == "1",
    "needs installed local profiles",
)
class InstalledInspections(unittest.TestCase):
    def test_registered_commands(self):
        hooks = json.loads((ROOT / ".codex/hooks.json").read_text())["hooks"]

        def call(event, expected):
            command = hooks[event["hook_event_name"]][0]["hooks"][0]
            p = subprocess.run(
                command["command"],
                shell=True,
                cwd=ROOT / "crates",
                input=json.dumps(event),
                capture_output=True,
                text=True,
                timeout=command["timeout"],
            )
            self.assertEqual(p.returncode, expected, p.stderr)
            return p.stdout

        cases = {
            name + " " + json.dumps({key: "test input" for key in r.fields}): r
            for name, r in hook.ROUTES.items()
        }
        cases["Prüfe die Architekturabhängigkeiten dieses Projekts."] = hook.DEFAULT
        cases["Ändere das README"] = None
        for prompt, route in cases.items():
            with self.subTest(prompt=prompt):
                event = dict(
                    session_id="test",
                    turn_id=str(uuid.uuid4()),
                    hook_event_name="UserPromptSubmit",
                    prompt="CG: " + prompt,
                )
                result = call(event, 0 if route else 2)
                if route:
                    context = json.loads(result)["hookSpecificOutput"][
                        "additionalContext"
                    ]
                    for item in (route.agent, route.skill, route.capability):
                        self.assertIn(item, context)
                    self.assertNotIn("test input", context)
                    if route == hook.DEFAULT:
                        self.assertIn("gateway-application", context)
                call(dict(event, hook_event_name="PreToolUse", tool_name="Bash"), 2)
                call(
                    dict(
                        event,
                        turn_id=str(uuid.uuid4()),
                        hook_event_name="PreToolUse",
                        tool_name="Bash",
                    ),
                    0,
                )
        ordinary = dict(
            session_id="test",
            turn_id=str(uuid.uuid4()),
            hook_event_name="UserPromptSubmit",
            prompt="Ändere das README ohne Push.",
        )
        result = call(ordinary, 0)
        binary, _, _ = hook.launcher()
        if binary.with_name("cg-prompt").is_file():
            context = json.loads(result)["hookSpecificOutput"]["additionalContext"]
            self.assertIn('"action_cues": ["modify"]', context)
            self.assertIn('"negated_cues": ["push"]', context)
            self.assertNotIn("inspection approved", context)
        else:
            self.assertEqual(result, "")
        call(dict(ordinary, hook_event_name="PreToolUse", tool_name="Bash"), 0)

    def test_revoked_authorization(self):
        _, _, options = hook.launcher()
        route = hook.DEFAULT
        profile = json.loads(
            hook.inspection_profile(options, route).read_text()
        )
        step = profile["mappings"][0]["canonical"]["policy"]["steps"][
            "step-condition.0"
        ]
        for grants, code in (
            ({}, "CG_CONSENT_REQUIRED"),
            ({route.capability: "DENIED"}, "CG_POLICY_DENIED"),
        ):
            with self.subTest(code=code), tempfile.TemporaryDirectory() as tmp:
                step["authorizations"] = grants
                file = Path(tmp) / "revoked.json"
                file.write_text(json.dumps(profile))
                with self.assertRaisesRegex(hook.Blocked, code):
                    hook.authorize("Abhängigkeiten", route, file)

    def test_normal_prompt_suggestions_are_not_tool_grants(self):
        hooks = json.loads((ROOT / ".codex/hooks.json").read_text())["hooks"]
        event = dict(
            session_id="test",
            turn_id=str(uuid.uuid4()),
            hook_event_name="UserPromptSubmit",
            prompt="Prüfe die MCP-Verbindung nach dem Update.",
        )

        def call(event):
            handler = hooks[event["hook_event_name"]][0]["hooks"][0]
            return subprocess.run(
                handler["command"],
                shell=True,
                cwd=ROOT,
                input=json.dumps(event),
                capture_output=True,
                text=True,
                timeout=handler["timeout"],
                check=True,
            ).stdout

        context = json.loads(call(event))["hookSpecificOutput"]["additionalContext"]
        self.assertIn("local_mcp", context)
        self.assertIn("quality-gate", context)
        self.assertNotIn(event["prompt"], context)
        self.assertEqual(
            call(dict(event, hook_event_name="PreToolUse", tool_name="Bash")), ""
        )
