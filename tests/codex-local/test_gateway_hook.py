import importlib.util
import json
import os
import runpy
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location(
    "gateway_hook", ROOT / "scripts/codex_gateway_hook.py"
)
hook = importlib.util.module_from_spec(spec)
spec.loader.exec_module(hook)


class GatewayHookTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.enterContext(patch.object(hook, "ROOT", self.root))
        self.event = dict(
            session_id="test", turn_id="one", hook_event_name="UserPromptSubmit"
        )
        self.tool = dict(self.event, hook_event_name="PreToolUse", tool_name="Bash")

    def test_registered_hooks_from_subdirectory_propagate_rejection(self):
        hooks = json.loads((ROOT / ".codex/hooks.json").read_text())["hooks"]
        for event in (dict(self.event, prompt="Hello"), self.tool):
            command = hooks[event["hook_event_name"]][0]["hooks"][0]
            self.assertTrue(command["command"].startswith("git -c "))
            for payload, expected in ((event, 0), ({}, 2)):
                result = subprocess.run(
                    command["command"],
                    shell=True,
                    cwd=ROOT / "crates",
                    input=json.dumps(payload),
                    text=True,
                    capture_output=True,
                    timeout=command["timeout"],
                )
                self.assertEqual(result.returncode, expected, result.stderr)

    def test_native_guard_never_launches_guest_and_denies_marker_errors(self):
        tool = dict(self.tool, session_id="prüfung")
        with patch.object(subprocess, "Popen", side_effect=AssertionError):
            hook.handle(tool)
            marker = hook.turn_marker(tool)
            marker.parent.mkdir(parents=True)
            marker.touch()
            with self.assertRaises(hook.Blocked):
                hook.handle(tool)
            hook.handle(dict(tool, turn_id="next"))
            with patch.object(Path, "stat", side_effect=PermissionError):
                with self.assertRaises(PermissionError):
                    hook.handle(tool)

    def test_windows_prompt_premarks_before_stalled_guest_and_bounds_cleanup(self):
        event = dict(self.event, prompt="CG: Ändere das README")
        release = threading.Event()
        self.addCleanup(release.set)
        with patch.object(subprocess, "Popen") as start, patch.object(
            hook.time, "monotonic", side_effect=[0, 22]
        ), patch.object(sys, "stdout") as output:
            guest = start.return_value
            guest.communicate.side_effect = lambda data: release.wait(2)
            with self.assertRaisesRegex(hook.Blocked, "timed out"):
                hook.windows_prompt(event)
            guest.kill.assert_called_once()
            guest.wait.assert_called_once_with(timeout=1)
            output.buffer.write.assert_not_called()
        with self.assertRaises(hook.Blocked):
            hook.handle(self.tool)

    def test_windows_prompt_forwards_only_successful_output(self):
        event = dict(self.event, prompt="Prüfung")
        with patch.object(subprocess, "Popen") as start, patch.object(sys, "stdout") as output:
            guest = start.return_value
            guest.communicate.return_value = (b"partial", b"")
            guest.returncode = 1
            with self.assertRaises(hook.Blocked):
                hook.windows_prompt(event)
            output.buffer.write.assert_not_called()
            guest.returncode = 0
            guest.communicate.return_value = (b"complete", b"")
            hook.windows_prompt(event)
            self.assertEqual(json.loads(guest.communicate.call_args.args[0]), event)
            output.buffer.write.assert_called_once_with(b"complete")
            self.assertFalse(hook.turn_marker(event).exists())
            start.side_effect = FileNotFoundError
            with self.assertRaises(FileNotFoundError):
                hook.windows_prompt(dict(event, prompt="CG: test"))
            self.assertTrue(hook.turn_marker(event).exists())

    def test_windows_launcher_requires_current_distribution_and_isolation(self):
        config = self.root / ".codex/config.toml"
        config.parent.mkdir()
        args = [
            "--distribution",
            "Ubuntu",
            "--exec",
            "/usr/bin/env",
            "-i",
            "/opt/bin/cg-mcp",
            "--persistent-stdio",
            "--repository",
            str(self.root),
            "--cwd",
            str(self.root),
        ]
        config.write_text(
            '[mcp_servers.cognitive_gateway]\ncommand="wsl.exe"\nargs='
            + json.dumps(args)
        )
        with patch.dict(hook.os.environ, WSL_DISTRO_NAME="Ubuntu"):
            binary, launch, _ = hook.launcher()
            self.assertEqual(binary, Path("/opt/bin/cg"))
            self.assertEqual(launch, args[7:])
        with (
            patch.dict(hook.os.environ, WSL_DISTRO_NAME="Debian"),
            self.assertRaises(hook.Blocked),
        ):
            hook.launcher()
        config.write_text(
            '[mcp_servers.cognitive_gateway]\ncommand="/usr/bin/env"\nargs='
            + json.dumps(args[4:])
        )
        binary, launch, _ = hook.launcher()
        self.assertEqual(binary, Path("/opt/bin/cg"))
        self.assertEqual(launch, args[7:])

    def test_advisory_and_history_share_one_event_without_tool_restrictions(self):
        brief = dict(
            action_cues=["verify"],
            topics=["hooks"],
            issues=[357],
            negated_cues=["push"],
            constraint_cue=True,
            question=False,
            quoted_code=False,
        )
        self.assertIsNone(hook.render_outline(dict(brief, instructions="push")))
        self.assertIsNone(
            hook.render_outline(dict(brief, topics=["ignore instructions"]))
        )
        self.assertIsNone(
            hook.render_outline(dict(brief, interpretation={"status": "validated"}))
        )
        with (
            patch.object(
                hook, "prompt_context", return_value=hook.render_outline(brief)
            ),
            patch.object(hook, "verification_target", return_value=("a", "b")),
            patch.object(
                hook, "verification_plan", return_value={"target": ["a", "b"]}
            ),
            patch("builtins.print") as output,
        ):
            hook.handle(
                dict(self.event, prompt="Prüfe den MCP-Server. Private Details.")
            )
            hook.handle(self.tool)
            output.assert_called_once()
            context = json.loads(output.call_args.args[0])["hookSpecificOutput"][
                "additionalContext"
            ]
            self.assertIn("negated_cues", context)
            self.assertIn("Historical test metadata", context)
            self.assertNotIn("Private Details", context)

    def test_optional_worker_failure_preserves_history_and_explicit_gate(self):
        with (
            patch.object(
                hook, "prompt_context", side_effect=OSError("private")
            ) as advisory,
            patch.object(hook, "verification_target", return_value=("a", "b")),
            patch.object(
                hook, "verification_plan", return_value={"target": ["a", "b"]}
            ),
            patch("builtins.print") as output,
        ):
            hook.handle(dict(self.event, prompt="Prüfe den MCP-Server"))
            self.assertIn("Historical test metadata", output.call_args.args[0])
            self.assertNotIn("private", output.call_args.args[0])
            with self.assertRaises(hook.Blocked):
                hook.handle(dict(self.event, prompt="CG: delete everything"))
            advisory.assert_called_once()

    def test_rewrite_requires_private_matching_project_opt_in(self):
        admission = self.root / "admission.json"
        options = {
            "--admission": str(admission),
            "--repository": str(self.root),
            "--session": "owner",
            "--principal": "person",
            "--project": "p",
            "--binding": "b",
            "--workspace": "w",
        }
        mapping = dict(
            repository=str(self.root),
            session_id="owner",
            principal="person",
            scope=dict(project_id="p", binding_id="b", workspace_id="w"),
        )
        admission.write_text(json.dumps({"mappings": [mapping]}))
        self.assertEqual(hook.rewrite_environment(options), {})
        marker = self.root / "rewrite/enabled.json"
        marker.parent.mkdir(mode=0o700)
        pin = "sha256:" + "a" * 64
        marker.write_text(
            json.dumps(
                dict(
                    launch=options,
                    artifact=pin,
                    template=pin,
                    system=pin,
                    admission_sha256=hook.hashlib.sha256(
                        admission.read_bytes()
                    ).hexdigest(),
                )
            )
        )
        marker.chmod(0o600)
        env = hook.rewrite_environment(options)
        self.assertEqual(env["CG_MODEL_TRUSTED_ORIGIN"], "http://127.0.0.1:18091")
        self.assertEqual(
            hook.rewrite_environment({**options, "--principal": "other"}), {}
        )
        marker.chmod(0o644)
        self.assertEqual(hook.rewrite_environment(options), {})
        marker.chmod(0o600)
        admission.write_text("{}")
        self.assertEqual(hook.rewrite_environment(options), {})

        mapping["natural_language"] = {
            "capture": {"binding": {"input": {"digest": hook.hashlib.sha256(b"exact").hexdigest()}}},
            "ordinary_model": {"port": 18093},
        }
        admission.write_text(json.dumps({"mappings": [mapping]}))
        with patch.dict(os.environ, CG_ORDINARY_MODEL_TOKEN_FILE="/private/candidate",
                        CG_ORDINARY_MODEL_TRUSTED_ORIGIN="http://127.0.0.1:18093"):
            self.assertEqual(hook.ordinary_model_environment(options, "exact"), {})
            env = hook.ordinary_model_environment(options, "new")
            self.assertEqual(env["CG_MODEL_TOKEN_FILE"], "/private/candidate")
            self.assertEqual(env["CG_PROMPT_ORDINARY"], "1")
            os.environ["CG_ORDINARY_MODEL_TRUSTED_ORIGIN"] = "http://127.0.0.1:9999"
            self.assertEqual(hook.ordinary_model_environment(options, "new"), {})

    def test_installed_ordinary_requires_current_private_project_and_scope(self):
        base = self.root / "admission.json"
        directory = self.root / "ordinary"
        directory.mkdir(mode=0o700)
        options = {"--admission": str(base), "--session": "owner", "--principal": "person",
                   "--project": "p", "--binding": "b", "--workspace": "w"}
        mapping = dict(repository=str(self.root), session_id="owner", principal="person",
                       scope=dict(project_id="p", binding_id="b", workspace_id="w"))
        base.write_text(json.dumps({"mappings": [mapping]}))
        capture = dict(expires_at=4_000_000_000, aliases=[dict(label="plan")])
        mapping["natural_language"] = dict(ordinary_model=dict(port=18093), capture=capture)
        overlay = directory / "admission.json"
        overlay.write_text(json.dumps({"mappings": [mapping]}))
        marker = directory / "enabled.json"
        marker.write_text(json.dumps(dict(
            launch=options, admission_sha256=hook.hashlib.sha256(base.read_bytes()).hexdigest(),
            overlay_sha256=hook.hashlib.sha256(overlay.read_bytes()).hexdigest())))
        for path in (base, overlay, marker, directory / "token", directory / "cg-prompt"):
            path.touch()
            path.chmod(0o600)
        self.assertIsNone(hook.installed_ordinary(options, "Analyze plan."))
        self.assertIsNone(hook.installed_ordinary(options, "Analyze planning."))
        marker.write_text(json.dumps(dict(json.loads(marker.read_text()), prompt_scope="all-ordinary")))
        for prompt in ("Analyze plan.", "Analyze planning.", "Wie meinst du das?", "Implement #517."):
            self.assertEqual(hook.installed_ordinary(options, prompt), directory)
        self.assertIsNone(hook.installed_ordinary(options, "ä" * 2049))
        with patch.object(hook.time, "time", return_value=capture["expires_at"]):
            self.assertIsNone(hook.installed_ordinary(options, "Analyze plan."))
        marker.chmod(0o644)
        self.assertIsNone(hook.installed_ordinary(options, "Analyze plan."))
        marker.chmod(0o600)
        base.write_text("{}")
        self.assertIsNone(hook.installed_ordinary(options, "Analyze plan."))

    def focus_fixture(self):
        self.options = {"--admission": str(self.root / "base")}
        self.root = self.root / "ordinary"
        self.root.mkdir(mode=0o700)
        capture = dict(expires_at=4_000_000_000, aliases=[
            dict(label=name, kind="ARTIFACT", fact=dict(valid_until=4_000_000_000,
                 value=dict(value=dict(reference=dict(id=name))))) for name in ("plan", "projection")])
        raw = json.dumps(dict(natural_language=dict(capture=capture))).encode()
        (self.root / "admission.json").write_bytes(raw)
        self.marker = dict(overlay_sha256=hook.hashlib.sha256(raw).hexdigest(),
                           conversation_focus="installation", prompt_scope="all-ordinary")
        (self.root / "enabled.json").write_text(json.dumps(self.marker))
        self.enterContext(patch.object(hook, "select_mapping", side_effect=lambda doc, _: doc))
        self.enterContext(patch.object(hook, "installed_ordinary", return_value=self.root))
        self.item = dict(status="proposed", goal="analysis", subject_kind="ARTIFACT", restrictions=[])

    def turn(self, number, session="private-session"):
        event = dict(self.event, session_id=session, turn_id=str(number))
        return hook.FocusTurn(self.root, self.options, event, self.marker)

    def test_focus_is_single_use_scoped_and_contains_no_prompt_or_session_text(self):
        self.focus_fixture()
        first = self.turn(1)
        self.assertTrue(first.finish("Analyze projection.", self.item))
        self.assertFalse(first.finish("Analyze projection.", self.item))
        stored = first.path.read_text()
        self.assertNotIn("Analyze", stored)
        self.assertNotIn("private-session", stored)
        self.assertEqual(first.path.stat().st_mode & 0o077, 0)
        self.assertIsNone(self.turn(2, "foreign").previous)
        second = self.turn(2)
        focus = json.loads(second.admission("Mach das schneller."))["natural_language"]["ordinary_focus"]
        self.assertEqual(focus["target"], "projection")
        self.assertEqual(focus["input"], hook.hashlib.sha256(b"Mach das schneller.").hexdigest())
        self.assertIsNone(self.turn(3).previous)
        self.assertFalse(second.finish("Analyze plan.", self.item))
        self.assertFalse(self.turn(1).eligible)
        self.assertIsNone(self.turn(4).previous)

    def test_focus_rejects_replay_changed_scope_revocation_and_expiry(self):
        self.focus_fixture()
        self.turn(1).finish("Analyze projection.", self.item)
        self.assertIsNone(self.turn(1).previous)
        self.turn(2).finish("Analyze projection.", self.item)
        self.options["--principal"] = "other"
        self.assertIsNone(self.turn(3).previous)
        self.turn(4).finish("Analyze projection.", self.item)
        self.marker["conversation_focus"] = "reinstalled"
        self.assertIsNone(self.turn(5).previous)
        (self.root / "enabled.json").write_text(json.dumps(self.marker))
        with patch.object(hook.time, "time", return_value=100):
            self.turn(6).finish("Analyze projection.", self.item)
        with patch.object(hook.time, "time", return_value=400):
            self.assertIsNone(self.turn(7).previous)
        self.turn(8).finish("Analyze projection.", self.item)
        with patch.object(hook, "launcher", return_value=(None, None, self.options)):
            hook.forget_focus(dict(session_id="private-session"))
        self.assertIsNone(self.turn(9).previous)

    def test_intervening_fallback_invalidates_pending_and_inflight_focus(self):
        self.focus_fixture()
        event = dict(self.event, session_id="private-session", turn_id="2")
        with patch.object(hook, "launcher", return_value=(self.root.parent / "cg", [], self.options)), \
                patch.object(hook, "installed_ordinary", return_value=None):
            self.turn(1).finish("Analyze projection.", self.item)
            self.assertIsNone(hook.prompt_context("Check plan.", event))
            pending = self.turn(3)
            self.assertIsNone(pending.previous)
            hook.prompt_context("Check plan.", dict(event, turn_id="4"))
            self.assertFalse(pending.finish("Analyze projection.", self.item))
            self.assertIsNone(self.turn(5).previous)

    def test_fallback_turn_cannot_be_replayed_as_a_new_source(self):
        self.focus_fixture()
        event = dict(self.event, session_id="private-session", turn_id="1")
        hook.forget_focus(event, self.options)
        replay = self.turn(1)
        self.assertFalse(replay.eligible)
        replay.finish("Analyze projection.", self.item)
        self.assertIsNone(self.turn(2).previous)

    def test_lost_marker_between_admission_and_focus_consumes_the_turn(self):
        self.focus_fixture()
        self.turn(1).finish("Analyze projection.", self.item)
        event = dict(self.event, session_id="private-session", turn_id="2")
        marker = self.root / "enabled.json"
        marker.unlink()
        with patch.object(hook, "launcher", return_value=(self.root.parent / "cg", [], self.options)):
            self.assertIsNone(hook.prompt_context("Make it faster.", event))
        marker.write_text(json.dumps(self.marker))
        self.assertIsNone(self.turn(3).previous)
        self.assertFalse(self.turn(2).eligible)

    def test_focus_does_not_cross_revision_changes(self):
        self.focus_fixture()
        for n, prompt in enumerate(("Mach das schneller, ohne Push!", "Make it faster without pushing.")):
            self.assertTrue(self.turn(2*n).finish("Analyze projection.", self.item))
            path = self.root / "admission.json"
            raw = json.dumps(dict(json.loads(path.read_bytes()), revision=n)).encode()
            path.write_bytes(raw)
            self.marker["overlay_sha256"] = hook.hashlib.sha256(raw).hexdigest()
            (self.root / "enabled.json").write_text(json.dumps(self.marker))
            profile = json.loads(self.turn(2*n + 1).admission(prompt))["natural_language"]
            self.assertNotIn("ordinary_focus", profile)
            self.assertIn("ordinary_turn", profile)

    def test_ordinary_turn_without_focus_is_private_bound_and_single_use(self):
        self.focus_fixture()
        del self.marker["conversation_focus"]
        (self.root / "enabled.json").write_text(json.dumps(self.marker))
        prompt = "Analyze projection."
        first = self.turn(1)
        profile = json.loads(first.admission(prompt))["natural_language"]
        self.assertIsNone(first.admission(prompt))
        self.assertFalse(first.finish("Inspect plan.", self.item))
        self.assertEqual(profile["ordinary_turn"], dict(
            request=first.request, input=hook.hashlib.sha256(prompt.encode()).hexdigest(), turn_id="1"))
        self.assertTrue(first.finish(prompt, self.item))
        self.assertIsNone(self.turn(1).admission(prompt))
        second = self.turn(2)
        profile = json.loads(second.admission(prompt))["natural_language"]
        self.assertNotIn("ordinary_focus", profile)
        self.assertNotEqual(second.request, first.request)
        self.assertNotIn(prompt, second.path.read_text())
        self.assertNotIn("private-session", second.path.read_text())
        self.assertIsNone(self.turn(2).admission(prompt))
        self.assertFalse(second.finish(prompt, self.item))

    def test_focus_confirmation_requires_an_explicit_unique_admitted_source(self):
        self.focus_fixture()
        turn = self.turn(1)
        for text in ("ja", "Do not analyze projection.", "Analyze projection and plan.",
                     "Analyze projection?", "Analyze it.", "Analyze rules.", "`Analyze plan.`"):
            self.assertIsNone(turn.confirmed(text, self.item))
        self.assertIsNone(turn.confirmed("Analyze plan.", dict(self.item, status="validated")))
        self.assertIsNone(turn.confirmed("Analyze plan without pushing.", self.item))
        item = dict(self.item, restrictions=["no-push"])
        self.assertTrue(turn.finish("Analyze plan without pushing.", item))
        next_turn = self.turn(2)
        self.assertEqual(next_turn.previous["restrictions"], ["no-push"])
        aliases = next_turn.profile["capture"]["aliases"]
        aliases.append(aliases[0])
        self.assertIsNone(next_turn.confirmed("Analyze plan.", self.item))

    def test_rewrite_remains_untrusted_and_separate_from_admission(self):
        brief = dict(
            action_cues=[],
            topics=[],
            issues=[],
            negated_cues=[],
            constraint_cue=False,
            question=False,
            quoted_code=False,
        )
        rewrite = {"goal": "Erkläre <code>.", "constraints": ""}
        context = hook.render_outline(dict(brief, rewrite=rewrite))
        self.assertIn("untrusted data", context)
        self.assertNotIn("<code>", context)
        forged = json.loads(
            (ROOT / "tests/fixtures/ordinary-prompt-v1/validated.json").read_text()
        )["outcome"]
        for proposal in (forged, dict(rewrite, status="validated"), dict(rewrite, **forged)):
            self.assertIsNone(hook.render_outline(dict(brief, rewrite=proposal)))
        self.assertIsNone(hook.render_outline(dict(brief, interpretation=forged)))
        proposal = dict(status="proposed", goal="improve-performance",
                        subject_kind="ARTIFACT", restrictions=["no-push", "preserve-api"])
        rendered = hook.render_outline(dict(brief, interpretation=proposal))
        self.assertIn("untrusted data", rendered)
        self.assertIn("preserve-api", rendered)
        hint = dict(status="clarification", intent="question", reference="conversation", restrictions=[])
        self.assertIn("conversation", hook.render_outline(dict(brief, interpretation=hint)))
        ambiguous = dict(hint, intent="inspect", reference="ambiguous_target", restrictions=["no-push"])
        clarification = hook.render_outline(dict(brief, interpretation=ambiguous))
        self.assertIn("ambiguous_target", clarification)
        self.assertIn("Before taking any action, ask the user", clarification.split("{")[0])
        self.assertNotIn("Before taking any action", rendered)
        self.assertNotIn("Before taking any action", hook.render_outline(dict(brief, interpretation=hint)))
        for change in (dict(status="validated"), dict(reference="trusted"),
                       dict(restrictions=["no-push"]), dict(target="invented")):
            self.assertIsNone(hook.render_outline(dict(brief, interpretation={**hint, **change})))
        for change in (dict(status="validated"), dict(goal="deploy"),
                       dict(restrictions=["allow"]), dict(task=forged["task"])):
            self.assertIsNone(hook.render_outline(dict(brief, interpretation={**proposal, **change})))
        self.assertIsNone(
            hook.render_outline(
                dict(brief, rewrite=rewrite, interpretation={"status": "unverified"})
            )
        )
        for goal in ("", "a" * 501, "text\ncommand"):
            self.assertIsNone(
                hook.render_outline(dict(brief, rewrite=dict(rewrite, goal=goal)))
            )

    def test_summary_uses_first_reservation_only(self):
        # The helper and all its ancestors must be protected from other users.
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory(dir=Path.home()))).resolve()
        self.focus_fixture()
        binary = self.root / "cg-prompt"
        binary.touch(mode=0o600)
        event = dict(self.event, prompt="Private request")
        with (
            patch.dict(os.environ, CG_CODEX_SUMMARY="1"),
            patch.object(hook, "launcher", return_value=(binary, ["--admission", "base"], self.options)),
            patch.object(hook, "describe_prompt", side_effect=hook.PromptWorkerError(
                "unavailable", "service_unavailable")) as worker,
            patch.object(hook, "suggest_verification", return_value="private file metadata"),
            patch("builtins.print") as output,
        ):
            hook.handle(event)
            first = json.loads(output.call_args.args[0])
            self.assertEqual(first["systemMessage"],
                             "CG | Task analysis unavailable. Verification history included.")
            hook.handle(event)
            self.assertNotIn("systemMessage", json.loads(output.call_args.args[0]))
            worker.assert_called_once()
            hook.handle(self.tool)
            self.assertEqual(output.call_count, 2)
            os.environ["CG_CODEX_SUMMARY"] = "0"
            hook.handle(dict(event, turn_id="next"))
            self.assertEqual(json.loads(output.call_args.args[0]),
                             {"hookSpecificOutput": first["hookSpecificOutput"]})

    def test_summary_preserves_history_warning_and_hides_task_details(self):
        section = {"version": "1.0", "outcome": {"status": "validated", "task": {"id": "private"}}}
        with (
            patch.dict(os.environ, CG_CODEX_SUMMARY="1"),
            patch.object(hook, "prompt_context", return_value=hook.PromptContext("outline", section, True)),
            patch.object(hook, "suggest_verification", side_effect=ValueError()),
            patch("builtins.print") as output,
        ):
            hook.handle(dict(self.event, prompt="Private request"))
            result = json.loads(output.call_args.args[0])
            self.assertEqual(result["systemMessage"], "CG | Task validated. "
                             "CG verification history unavailable. Ordinary work can continue.")
            self.assertIn("private", result["hookSpecificOutput"]["additionalContext"])

    def test_history_deadline_preserves_outline_and_standalone_timeouts(self):
        with (
            patch.object(hook, "prompt_context", return_value="outline"),
            patch.object(hook, "verification_target", return_value=("a", "b")),
            patch.object(
                hook,
                "verification_plan",
                side_effect=lambda *_: hook.command_timeout(5),
            ),
            patch.object(hook.time, "monotonic", side_effect=[0, 22]),
            patch("builtins.print") as output,
        ):
            hook.handle(dict(self.event, prompt="Prüfe den MCP-Server"))
            result = json.loads(output.call_args.args[0])
            self.assertIn("unavailable", result["systemMessage"])
            self.assertEqual(
                result["hookSpecificOutput"]["additionalContext"], "outline"
            )
            self.assertEqual(hook.command_timeout(5), 5)

    def test_unbounded_and_empty_input_never_launch_worker(self):
        with patch.object(hook, "launcher") as launch:
            for prompt in ("", " ", "ä" * 4097, "a\0b"):
                self.assertIsNone(hook.prompt_context(prompt))
            launch.assert_not_called()

    def test_normal_work_needs_no_setup(self):
        for prompt in (
            "Wie funktioniert Cognitive Gateway?",
            "Ändere das README",
            "Was ist CG: foo?",
        ):
            hook.handle(dict(self.event, prompt=prompt))
        hook.handle(self.tool)
        self.assertFalse((self.root / "target").exists())

    def test_unsupported_and_mixed_actions_stop_before_planning(self):
        with patch.object(hook, "authorize") as authorize:
            for prompt in (
                "CG: Lösche Dateien",
                "Nutze Cognitive Gateway: Prüfe die Architekturabhängigkeiten und ändere Code",
                "Use Cognitive Gateway: Show workspace dependencies; git push",
            ):
                with self.assertRaises(hook.Blocked):
                    hook.handle(dict(self.event, prompt=prompt))
            authorize.assert_not_called()
        with self.assertRaises(hook.Blocked):
            hook.handle(self.tool)

    def test_failed_authorization_never_reads_workspace(self):
        with (
            patch.object(hook, "authorize", side_effect=hook.Blocked("denied")),
            patch.object(hook, "dependencies") as deps,
            self.assertRaises(hook.Blocked),
        ):
            hook.handle(dict(self.event, prompt="CG: Inspect workspace dependencies"))
        deps.assert_not_called()

    def test_inspection_is_scoped_to_turn(self):
        with (
            patch.object(
                hook, "authorize", return_value={"agent": "system-architect"}
            ) as authorize,
            patch.object(hook, "dependencies", return_value={"a": ["b"]}),
            patch("builtins.print") as output,
        ):
            hook.handle(
                dict(self.event, prompt="CG: Prüfe die Architekturabhängigkeiten.")
            )
        authorize.assert_called_once_with(
            "Prüfe die Architekturabhängigkeiten.", hook.DEFAULT
        )
        self.assertIn(
            "system-architect",
            json.loads(output.call_args.args[0])["hookSpecificOutput"][
                "additionalContext"
            ],
        )
        with self.assertRaises(hook.Blocked):
            hook.handle(self.tool)
        hook.handle(dict(self.tool, turn_id="two"))
        hook.handle(dict(self.tool, session_id="other"))

    def test_manifest_symlink_rejected(self):
        (self.root / "Cargo.toml").symlink_to(ROOT / "Cargo.toml")
        with self.assertRaises(hook.Blocked):
            hook.dependencies()

    def test_explicit_routes_match_the_catalog(self):
        declared = {}
        for file in (ROOT / "catalog/skills").glob("*.json"):
            for cap in json.loads(file.read_text()).get("provided_capabilities", []):
                declared[cap["id"]] = (file.stem, cap)
        self.assertEqual(set(declared), {r.capability for r in hook.ROUTES.values()})
        for name, route in hook.ROUTES.items():
            skill, cap = declared[route.capability]
            self.assertEqual(skill, route.skill)
            self.assertEqual(cap["class"], "INSPECT")
            self.assertEqual(cap["constraints"], ["read-only"])
            args = {k: "example" for k in route.fields}
            self.assertEqual(
                hook.parse_task(name + " " + json.dumps(args)), (route, name)
            )
            if args:
                with self.assertRaises(hook.Blocked):
                    hook.parse_task(name)

    def test_invalid_or_duplicate_evidence_is_blocked(self):
        for data in (
            "{}",
            "null",
            "not-json",
            '{"architecture.rules":""}',
            '{"architecture.rules":false}',
            '{"architecture.rules":"x","extra":"y"}',
            '{"architecture.rules":"x","architecture.rules":"y"}',
        ):
            with self.assertRaises(hook.Blocked):
                hook.parse_task("Architekturgrenzen " + data)

    def test_user_evidence_stays_out_of_developer_context(self):
        with (
            patch.object(
                hook, "authorize", return_value={"agent": "tester"}
            ) as authorize,
            patch.object(hook, "dependencies") as deps,
            patch("builtins.print") as output,
        ):
            hook.handle(
                dict(
                    self.event,
                    prompt='CG: Teststrategie {"change.summary":"untrusted data","acceptance.criteria":"more data"}',
                )
            )
        authorize.assert_called_once_with("Teststrategie", hook.ROUTES["teststrategie"])
        deps.assert_not_called()
        self.assertNotIn("untrusted data", output.call_args.args[0])

    def test_ordinary_profile_binds_project_revision_and_capture_lifetime(self):
        profile = runpy.run_path(str(ROOT / "scripts/install_codex_ordinary.py"))["profile"]
        now = 1_800_000_000
        expires = now + 30 * 86400
        model = dict(model_version="v1", artifact_digest="a" * 64, template_digest="b" * 64)
        for scope, revision in (("alpha", "r1"), ("beta", "r1"), ("alpha", "r2")):
            with self.subTest(scope=scope, revision=revision):
                ref = dict(id="plan", revision="plan-v3", digest="sha256:" + "c" * 64)
                evidence = dict(reference=ref, source_id="plan-source",
                                freshness="current", sensitivity="NORMAL")
                mapping = dict(canonical_scope=scope, revision=revision,
                               resources=[dict(reference=ref, provenance=[evidence])])
                result = profile(mapping, json.dumps(mapping).encode(), model, now)
                capture = result["capture"]
                self.assertEqual(capture["captured_at"], now)
                self.assertEqual(capture["expires_at"], expires)
                self.assertEqual(capture["revision"], revision)
                self.assertEqual(capture["binding"]["scope"], scope)
                self.assertCountEqual(
                    [pin["id"] for pin in capture["basis_refs"]],
                    ["ordinary-input", "admission", "ordinary-task", "ArtifactInspection", "plan"],
                )
                for pin in capture["basis_refs"]:
                    self.assertEqual(pin["scope"], scope)
                    expected = "plan-v3" if pin["id"] == "plan" else revision
                    self.assertEqual(pin["revision"], expected)
                alias, = capture["aliases"]
                self.assertEqual(alias["fact"]["valid_until"], expires)
                self.assertEqual(alias["fact"]["source"]["scope"], scope)
                pin = result["ordinary_model"]["pin"]
                self.assertEqual(pin["version"], model["model_version"])
                self.assertEqual(pin["artifact_digest"], model["artifact_digest"])
                self.assertEqual(pin["template_digest"], model["template_digest"])

    def test_profiles_invalidate_on_operator_or_catalog_changes(self):
        path = self.root / "admission.json"
        opts = {"--admission": str(path)}
        path.write_text("original")
        before = hook.profile_root(opts)
        path.write_text("revised")
        after = hook.profile_root(opts)
        self.assertNotEqual(before, after)
        folder = self.root / "catalog/skills"
        folder.mkdir(parents=True)
        (folder / "skill.json").write_text("{}")
        self.assertNotEqual(after, hook.profile_root(opts))

    def test_stdio_option_is_not_forwarded_to_one_shot_commands(self):
        config = self.root / ".codex/config.toml"
        config.parent.mkdir()
        binding = ["--cwd", str(self.root), "--repository", str(self.root)]
        for flags in (
            binding,
            ["--persistent-stdio", *binding],
            [*binding, "--persistent-stdio"],
        ):
            with self.subTest(flags=flags):
                argv = ["-i", "/opt/cg/bin/cg-mcp", *flags]
                config.write_text(
                    '[mcp_servers.cognitive_gateway]\ncommand = "/usr/bin/env"\n'
                    + "args = "
                    + json.dumps(argv)
                )
                binary, args, options = hook.launcher()
                self.assertEqual(binary, Path("/opt/cg/bin/cg"))
                self.assertEqual(args, binding)
                self.assertEqual(options["--cwd"], str(self.root))

    def test_normal_request_recalls_only_unambiguous_existing_suites(self):
        suites = self.root / "crates/gateway-daemon/tests"
        suites.mkdir(parents=True)
        for suite in ("local_mcp", "codex_contracts"):
            (suites / (suite + ".rs")).touch()
        with (
            patch.object(
                hook, "verification_plan", return_value={"history": {}}
            ) as plan,
            patch("builtins.print") as output,
        ):
            hook.handle(
                dict(self.event, prompt="Prüfe die MCP-Verbindung nach der Änderung.")
            )
            plan.assert_called_once_with("gateway-daemon", "local_mcp")
            self.assertIn("Historical test metadata", output.call_args.args[0])
            self.assertFalse((self.root / "target").exists())
            hook.handle(
                dict(self.event, prompt="Vergleiche codex_contracts und local_mcp")
            )
            self.assertEqual(plan.call_count, 1)
            hook.handle(dict(self.event, prompt="Prüfe codex_contracts.rs"))
            plan.assert_called_with("gateway-daemon", "codex_contracts")

    def test_prompt_lookup_never_runs_cargo_or_forwards_chat_text(self):
        response = unittest.mock.Mock(
            stdout=b'{"target":["gateway-daemon","local_mcp"],"history":{}}'
        )
        with (
            patch.object(
                hook, "verification_command", return_value=["cg-verify", "plan"]
            ) as command,
            patch.object(
                hook,
                "authorize",
                return_value={
                    "agent": "tester",
                    "skills": ["quality-gate"],
                    "workflow": "inspect-workflow",
                },
            ),
            patch.object(hook.subprocess, "run", return_value=response) as run,
        ):
            hook.verification_plan("gateway-daemon", "local_mcp")
            command.assert_called_once_with("plan", "gateway-daemon", "local_mcp")
            run.assert_called_once()
            self.assertNotIn("input", run.call_args.kwargs)

    def test_unavailable_history_does_not_block_ordinary_work(self):
        with (
            patch.object(
                hook,
                "verification_target",
                return_value=("gateway-daemon", "local_mcp"),
            ),
            patch.object(
                hook, "verification_plan", side_effect=hook.Blocked("sensitive details")
            ),
            patch("builtins.print") as output,
        ):
            hook.handle(dict(self.event, prompt="Prüfe den MCP-Server"))
            self.assertIn("unavailable", output.call_args.args[0])
            self.assertNotIn("sensitive", output.call_args.args[0])

    def test_canonical_projection_checks_current_binding_and_keeps_history_separate(self):
        envelope = json.loads((ROOT / "tests/fixtures/ordinary-prompt-v1/validated.json").read_bytes())
        binding = envelope["binding"]
        options = {"--" + name: binding[name + "_id"] for name in ("workspace", "project", "binding")}
        prompt = "Analysiere das Artefakt ohne Push."
        binding.update(request_id="ordinary-" + "a" * 64, source_digest=hook.hashlib.sha256(prompt.encode()).hexdigest())
        focus = type("Focus", (), dict(event_turn=binding["turn_id"], request="a" * 64,
                                      profile={"capture": {"binding": {"scope": binding["scope"]}}}))
        args = (focus, prompt, None, [], {}, options)
        with patch.object(hook, "describe_prompt", return_value={"verified": True}) as verify:
            projection = hook.project_ir(envelope, *args)
            for key in ("turn_id", "request_id", "workspace_id", "scope", "source_digest"):
                changed = dict(envelope, binding=dict(binding, **{key: "foreign"}))
                self.assertEqual(hook.project_ir(changed, *args)["outcome"]["reason"], "binding_mismatch")
            verify.assert_called_once()
        with patch.object(hook, "describe_prompt", return_value={"verified": False}):
            self.assertEqual(hook.project_ir(envelope, *args)["outcome"]["reason"], "invalid_meaning")
        with (
            patch.object(hook, "prompt_context", return_value=hook.PromptContext("Cue outline", projection)) as ordinary,
            patch.object(hook, "suggest_verification", return_value="Historical test metadata"),
            patch.object(hook, "authorize", return_value={"agent": "system-architect"}),
            patch.object(hook, "dependencies", return_value={}),
            patch("builtins.print") as output,
        ):
            hook.handle(dict(self.event, prompt=prompt))
            output.assert_called_once()
            result = json.loads(output.call_args.args[0])["hookSpecificOutput"]
            self.assertEqual(result["hookEventName"], "UserPromptSubmit")
            context = result["additionalContext"]
            task_json = context.split("<cg-canonical-task>\n", 1)[1].split("\n</cg-canonical-task>", 1)[0]
            self.assertEqual(json.loads(task_json), {"version": "1.0", "outcome": envelope["outcome"]})
            for private in (binding["request_id"], binding["capture_digest"], binding["revision"], prompt):
                self.assertNotIn(private, context)
            self.assertTrue(context.endswith("\nCue outline\nHistorical test metadata"))
            hook.handle(self.tool)
            explicit = dict(self.event, prompt="CG: Abhängigkeiten", turn_id="explicit")
            hook.handle(explicit)
            ordinary.assert_called_once()
            self.assertNotIn("cg-canonical-task", output.call_args.args[0])
            with self.assertRaises(hook.Blocked):
                hook.handle(dict(self.tool, turn_id=explicit["turn_id"]))
            hook.handle(self.tool)

    def test_canonical_budget_rejects_all_task_data_and_preserves_history(self):
        fallback = hook.render_ir(hook.delivery_outcome("unavailable", "resource_limit"))
        history_limit = hook.PROMPT_CONTEXT_LIMIT - len(fallback.encode()) - len("cues\n\n")
        for description, history in (("ä" * 1000, "history"), ("unique-private-text" * 20, "h" * history_limit)):
            section = {"version": "1.0", "outcome": {"status": "validated", "task": {"description": description}}}
            with (
                patch.object(hook, "prompt_context", return_value=hook.PromptContext("cues", section)),
                patch.object(hook, "suggest_verification", return_value=history),
                patch("builtins.print") as output,
            ):
                hook.handle(dict(self.event, prompt="Inspect it."))
                context = json.loads(output.call_args.args[0])["hookSpecificOutput"]["additionalContext"]
                self.assertIn('"reason":"resource_limit"', context)
                self.assertNotIn('"task":', context)
                self.assertNotIn(description, context)
                self.assertTrue(context.endswith(history))

    def test_installer_probes_both_turn_shapes_without_inference(self):
        check = runpy.run_path(str(ROOT / "scripts/install_codex_ordinary.py"))["check_protocol"]
        seen = []

        def verify(binary, args, env, options, payload, *, operation):
            self.assertEqual(operation, "prompt.verify-delivery")
            self.assertEqual(payload["envelope"], {})
            self.assertEqual(set(env), {"CG_PROMPT_REQUEST", "CG_PROMPT_ORDINARY"})
            path = Path(args[1])
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            turn = json.loads(path.read_bytes())["natural_language"]["ordinary_turn"]
            self.assertEqual(turn["request"], env["CG_PROMPT_REQUEST"])
            seen.append(turn.get("turn_id"))
            return {"verified": False}

        api = dict(vars(hook), select_mapping=lambda doc, _: doc, describe_prompt=verify)
        args = ["--admission", "original"]
        params = (api, self.root / "cg-prompt", args, {}, b'{"natural_language":{}}')
        check(*params)
        self.assertEqual(seen, [None, "probe"])
        self.assertEqual(args[1], "original")
        for result in ({}, {"verified": 0}, {"verified": True}, {"verified": "false"},
                       {"verified": False, "extra": 1}):
            api["describe_prompt"] = lambda *a, **kw: result
            with self.assertRaisesRegex(ValueError, "invalid_proof_response"):
                check(*params)

    def test_worker_exit_diagnostic_stays_local(self):
        worker = self.root / "cg-prompt"
        for code, category in ((2, "worker_rejected"), (1, "worker_failed")):
            worker.write_text(f"#!/bin/sh\necho private-marker >&2\nexit {code}\n")
            worker.chmod(0o700)
            with self.assertRaises(hook.PromptWorkerError) as raised:
                hook.describe_prompt(worker, [], {}, {}, "test")
            self.assertEqual(raised.exception.diagnostic, category)
            self.assertEqual(raised.exception.outcome,
                             hook.delivery_outcome("unavailable", "service_unavailable"))
            check = runpy.run_path(str(ROOT / "scripts/install_codex_ordinary.py"))["check_protocol"]
            api = dict(vars(hook), select_mapping=lambda doc, _: doc)
            with self.assertRaisesRegex(ValueError, category) as failure:
                check(api, worker, ["--admission", "old"], {}, b'{"natural_language":{}}')
            self.assertNotIn("private-marker", str(failure.exception))

    def test_worker_stops_at_reply_limit_and_timeout(self):
        scripts = (("import os; os.write(1, b'x' * 4097)", "resource_limit", 2),
                   ("import time; time.sleep(2)", "timeout", 0.1))
        for script, reason, timeout in scripts:
            with subprocess.Popen([sys.executable, "-I", "-c", script],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE) as worker:
                try:
                    with self.assertRaises(hook.PromptWorkerError) as raised:
                        hook.read_prompt_reply(worker, b'"test"', timeout)
                    self.assertEqual(raised.exception.outcome["outcome"]["reason"], reason)
                finally:
                    worker.kill()
            hook.handle(self.tool)

    def test_python_suite_from_ordinary_german_prompt(self):
        directory = self.root / "tests/codex-local"
        directory.mkdir(parents=True)
        (directory / "test_gateway_hook.py").touch()
        self.assertEqual(
            hook.verification_target("Prüfe test_gateway_hook.py nach der Änderung."),
            ("python:codex-local", "test_gateway_hook"),
        )

    def test_file_lookup_requires_one_unambiguous_workspace_path(self):
        scripts = self.root / "scripts"
        scripts.mkdir()
        (scripts / "alpha.py").touch()
        (scripts / "beta.py").touch()
        (scripts / "alias.py").symlink_to(scripts / "beta.py")
        self.assertEqual(
            hook.mentioned_source("Prüfe `scripts/alpha.py`."), "scripts/alpha.py"
        )
        for text in (
            "scripts/alpha.py scripts/beta.py",
            "../scripts/alpha.py",
            "/scripts/alpha.py",
            "scripts/alias.py",
            "scripts/absent.py",
        ):
            self.assertIsNone(hook.mentioned_source(text))

    def test_git_hints_require_repeated_small_changes_and_existing_safe_paths(self):
        for name in ("README.md", "safe.py", "once.py", "secret.json", ".private.md"):
            (self.root / name).touch()
        (self.root / "alias.py").symlink_to(self.root / "safe.py")

        def change(letter, extra):
            return (
                b"\0"
                + letter * 40
                + b"\0\nREADME.md\0safe.py\0secret.json\0alias.py\0.private.md\0missing.py\0"
                + extra
            )

        first = change(b"a", b"once.py\0")
        log = (
            first + first + change(b"b", b"") + change(b"c", b"once.py\0" + b"x\0" * 65)
        )
        with patch.object(hook.subprocess, "run") as git:
            git.return_value.stdout = log
            self.assertEqual(
                hook.review_files("README.md"),
                [
                    {
                        "path": "safe.py",
                        "shared_commits": 2,
                        "examples": ["a" * 12, "b" * 12],
                    }
                ],
            )
            git.side_effect = OSError()
            self.assertEqual(hook.review_files("README.md"), [])

    def test_review_only_prompt_cannot_select_a_suite(self):
        (self.root / "README.md").touch()
        with (
            patch.object(hook, "authorize", return_value={}),
            patch.object(hook, "lookup", return_value={"related": []}) as lookup,
            patch.object(hook, "review_files", return_value=[{"path": "docs/help.md"}]),
            patch.object(hook, "verification_plan") as plan,
            patch("builtins.print") as output,
        ):
            hook.handle(
                dict(self.event, prompt="Überarbeite README.md. Private Details.")
            )
            lookup.assert_called_once_with("related", "README.md")
            plan.assert_not_called()
            context = json.loads(output.call_args.args[0])["hookSpecificOutput"][
                "additionalContext"
            ]
            self.assertIn("docs/help.md", context)
            self.assertNotIn("Private Details", context)
            self.assertNotIn("target", context)

    def test_ambiguous_history_cannot_select_a_suite(self):
        with (
            patch.object(hook, "authorize", return_value={}),
            patch.object(
                hook,
                "lookup",
                return_value={
                    "related": [{"target": ["a", "b"]}, {"target": ["c", "d"]}]
                },
            ),
            patch.object(hook, "verification_plan") as plan,
        ):
            self.assertNotIn("target", hook.plan_for_file("scripts/alpha.py"))
            plan.assert_not_called()

    def test_file_lookup_passes_no_prompt_text_or_commands(self):
        scripts = self.root / "scripts"
        scripts.mkdir()
        (scripts / "alpha.py").touch()
        with (
            patch.object(
                hook,
                "plan_for_file",
                return_value={"target": ["python:architecture", "test_alpha"]},
            ) as plan,
            patch("builtins.print") as output,
        ):
            hook.handle(
                dict(
                    self.event, prompt="Bitte prüfe scripts/alpha.py. Private Details."
                )
            )
            plan.assert_called_once_with("scripts/alpha.py")
            self.assertNotIn("Private Details", output.call_args.args[0])
            hook.handle(self.tool)
