"""Opt-in exercise of the registered project commands and actual local CG host."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import uuid

from test_gateway_hook import ROOT, hook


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
            (hook.profile_root(options) / (route.capability + ".json")).read_text()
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
