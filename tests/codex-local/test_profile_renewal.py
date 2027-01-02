"""Use synthetic admissions and no external processes, model or credentials."""
import copy
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[2]


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


renewal = load("profile_renewal")
hook = load("codex_gateway_hook")
installer = load("install_codex_ordinary")


def write(path, data):
    path.write_text(json.dumps(data))
    path.chmod(0o600)


def fixture(root):
    root.mkdir(mode=0o700)
    scope = dict(project_id=root.name, workspace_id="workspace", binding_id="binding")
    resources = []
    for label, relative in renewal.SOURCES.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(label)
        doc = dict(path=relative, sha256=hashlib.sha256(path.read_bytes()).hexdigest())
        ref = dict(id=label, contract="cg.evidence", contract_version="1.0", revision="r1",
                   digest="sha256:" + renewal.digest(doc))
        origin = dict(reference=ref, source_id=label, source_revision="r1",
                      freshness="current", sensitivity="NORMAL")
        resources.append(dict(scope=scope, reference=ref, document=doc, provenance=[origin]))
    return dict(repository=str(root), principal="operator", scope=scope, session_id="session",
                canonical_scope=root.name, revision="v1", resources=resources)


class Renewal(unittest.TestCase):
    def setUp(self):
        private = Path(self.enterContext(tempfile.TemporaryDirectory(dir=Path.home())))
        self.root = private / "project"
        self.mapping = fixture(self.root)
        self.base = private / "admission.json"
        self.directory = private / "ordinary"
        self.directory.mkdir(mode=0o700)
        self.options = {"--admission": str(self.base), "--session": "session",
                        "--workspace": "workspace", "--project": "project",
                        "--principal": "operator", "--binding": "binding"}
        self.enterContext(patch.object(hook, "ROOT", self.root))
        self.enterContext(patch.object(installer, "ROOT", self.root))
        self.enterContext(patch.object(hook, "launcher",
                                       return_value=(private / "cg", ["--admission", str(self.base)],
                                                     self.options)))
        self.enterContext(patch.object(installer, "check_protocol"))
        self.ready = self.enterContext(patch.object(installer, "check_ready"))
        (self.root / "schemas").mkdir()
        (self.root / "schemas/artifact-inspection-output.schema.json").write_text("{}")
        write(self.base, dict(mappings=[self.mapping]))
        for name in ("token", "cg-prompt"):
            write(self.directory / name, {})
        self.registry = self.directory / "state/registry.json"
        self.registry.parent.mkdir(mode=0o700)
        model = dict(model_version="v1", artifact_digest="a"*64, template_digest="b"*64,
                     lifecycle="active", qualification_status="passed",
                     qualification_suite="ordinary-candidate-v1")
        self.registry_data = dict(aliases={"semantic-interpreter": installer.MODEL},
                                  profiles={installer.MODEL: dict(profile=model, evidence=dict(passed=True))})
        write(self.registry, self.registry_data)

    def install(self):
        installer._install(vars(hook), [], self.options, self.directory, self.base,
                           vars(renewal), False, True)

    def test_isolated_projects_and_unchanged_files(self):
        other = self.root.parent / "control"
        control = fixture(other)
        before = renewal.evidence(other, control)
        self.install()
        marker = self.directory / "enabled.json"
        original = marker.stat().st_mtime_ns
        for relative in renewal.SOURCES.values():
            path = self.root / relative
            path.touch()
            (self.root / "unrelated").write_text("new")
            self.assertEqual(hook.installed_ordinary(self.options, "inspect"), self.directory)
            self.assertEqual(original, marker.stat().st_mtime_ns)
            old = path.read_bytes()
            path.write_bytes(b"edited")
            with self.assertRaisesRegex(ValueError, "confirmation_required"):
                hook.installed_ordinary(self.options, "inspect")
            self.assertEqual(renewal.evidence(other, control), before)
            path.write_bytes(old)

    def test_source_denials(self):
        path = self.root / "QUALITY.md"
        path.chmod(0)
        with self.assertRaises(ValueError):
            renewal.evidence(self.root, self.mapping)
        path.unlink()
        with self.assertRaises(ValueError):
            renewal.evidence(self.root, self.mapping)
        outside = self.root.parent / "outside"
        outside.write_text("rules")
        path.symlink_to(outside)
        with self.assertRaises(ValueError):
            renewal.evidence(self.root, self.mapping)
        path.unlink()
        os.mkfifo(path)
        with self.assertRaises(ValueError):
            renewal.evidence(self.root, self.mapping)
        with self.assertRaisesRegex(ValueError, "invalid_path"):
            renewal.source_digest(self.root, "../outside")

    def test_hardlink_and_redirected_directory(self):
        os.link(self.root / "QUALITY.md", self.root.parent / "other")
        with self.assertRaisesRegex(ValueError, "invalid_source"):
            self.install()
        (self.root.parent / "other").unlink()
        directory = self.root / "documentation"
        moved = directory.rename(self.root.parent / "elsewhere")
        directory.symlink_to(moved)
        with self.assertRaisesRegex(ValueError, "source_unavailable"):
            self.install()

    def test_duplicate_and_missing_resource(self):
        mapping = copy.deepcopy(self.mapping)
        mapping["resources"].append(mapping["resources"][0])
        with self.assertRaisesRegex(ValueError, "invalid_reference"):
            renewal.evidence(self.root, mapping)
        mapping["resources"].clear()
        with self.assertRaisesRegex(ValueError, "missing_source"):
            renewal.evidence(self.root, mapping)

    def test_metadata_and_identity_are_bound(self):
        self.install()
        for key, value in [("freshness", "stale"), ("source_id", "other"),
                           ("sensitivity", "SECRET"), ("source_revision", "r2")]:
            mapping = copy.deepcopy(self.mapping)
            mapping["resources"][0]["provenance"][0][key] = value
            with self.assertRaisesRegex(ValueError, "invalid_provenance"):
                renewal.evidence(self.root, mapping)
        for key in ["revision", "principal", "canonical_scope", "session_id"]:
            self.assertNotEqual(renewal.evidence(self.root, self.mapping),
                                renewal.evidence(self.root, dict(self.mapping, **{key: "changed"})))
        self.mapping["resources"][0]["scope"] = {}
        write(self.base, dict(mappings=[self.mapping]))
        with self.assertRaisesRegex(ValueError, "invalid_reference"):
            self.install()

    def test_registry_drift_and_ambiguous_values(self):
        self.install()
        profile = self.registry_data["profiles"][installer.MODEL]["profile"]
        profile["model_version"] = "v2"
        write(self.registry, self.registry_data)
        with self.assertRaisesRegex(ValueError, "wrong_model"):
            hook.installed_ordinary(self.options, "inspect")
        profile["lifecycle"] = "inactive"
        write(self.registry, self.registry_data)
        with self.assertRaisesRegex(ValueError, "unqualified_model"):
            self.install()
        self.registry.write_text('{"aliases": {}, "aliases": {}}')
        with self.assertRaisesRegex(ValueError, "invalid_registry"):
            hook.installed_ordinary(self.options, "inspect")

    def test_change_during_probe_cannot_activate(self):
        installer.check_protocol.side_effect = lambda *a: (self.root / "QUALITY.md").write_text("new")
        with self.assertRaisesRegex(ValueError, "confirmation_required"):
            self.install()
        self.assertFalse((self.directory / "enabled.json").exists())

    def test_change_during_inference_withholds_delivery(self):
        self.install()
        def change(*args):
            (self.root / "QUALITY.md").write_text("changed")
            return {"canonical_ir": {"version": "1.0", "outcome": {"status": "unsupported"}}}
        with patch.object(hook, "describe_prompt", side_effect=change) as invoked:
            result = hook.prompt_context("Inspect rules.")
            self.assertEqual(result.canonical_ir["outcome"]["reason"], "binding_mismatch")
            self.assertIsNone(hook.prompt_context("Inspect rules."))
            invoked.assert_called_once()

    def test_withdrawal_during_turn_with_focus_reservation(self):
        self.install()
        event = dict(session_id="test", turn_id="one")
        def withdraw(*args):
            (self.directory / "enabled.json").unlink()
            return {}
        with patch.object(hook, "describe_prompt", side_effect=withdraw), \
                patch.object(hook, "observe_dashboard"):
            result = hook.prompt_context("Inspect rules.", event)
        self.assertEqual(result.canonical_ir["outcome"]["reason"], "binding_mismatch")
        self.assertIsNone(result.outline)

    def test_change_during_verification_history_discards_outline_and_task(self):
        self.install()
        for path in [*(self.root / p for p in renewal.SOURCES.values()), self.directory / "enabled.json"]:
            with self.subTest(path=path):
                original = path.read_bytes()
                def change(prompt):
                    path.unlink()
                    return "verified history"
                section = hook.delivery_outcome("unsupported", "old_reason")
                with patch.object(hook, "describe_prompt", return_value={}), \
                        patch.object(hook, "project_ir", return_value=section), \
                        patch.object(hook, "render_outline", return_value="old_outline"), \
                        patch.object(hook, "suggest_verification", side_effect=change), \
                        patch("builtins.print") as output:
                    hook.ordinary_prompt("Inspect rules.")
                value = output.call_args.args[0]
                self.assertIn("verified history", value)
                self.assertIn("binding_mismatch", value)
                self.assertNotIn("old_reason", value)
                self.assertNotIn("old_outline", value)
                path.write_bytes(original)
                path.chmod(0o600)

    def test_only_newly_admitted_content_can_be_reinstalled(self):
        self.install()
        path = self.root / "QUALITY.md"
        path.write_text("changed")
        with self.assertRaisesRegex(ValueError, "confirmation_required"):
            self.install()
        resource = self.mapping["resources"][0]
        resource["document"]["sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
        resource["reference"].update(revision="r2", digest="sha256:" + renewal.digest(resource["document"]))
        resource["provenance"][0]["source_revision"] = "r2"
        write(self.base, dict(mappings=[self.mapping]))
        self.install()
        self.assertEqual(hook.installed_ordinary(self.options, "inspect"), self.directory)
        path.write_text("changed again")
        with self.assertRaisesRegex(ValueError, "confirmation_required"):
            hook.installed_ordinary(self.options, "inspect")
        with self.assertRaisesRegex(ValueError, "Disable"):
            installer._install(vars(hook), [], self.options, self.directory, self.base,
                               vars(renewal), False, False)

    def tick(self, now):
        _, args, options = hook.launcher()
        with renewal.locked(self.directory):
            return installer.renew(vars(hook), args, options, now)

    def enroll(self):
        with patch("time.time", return_value=1000000):
            self.install()
        installer.check_protocol.reset_mock()
        return 1000000 + 30 * 86400

    def test_renewal_preserves_enrollment_and_skips_unrelated_changes(self):
        expiry = self.enroll()
        anchor = self.directory / "enabled.json"
        original = anchor.read_bytes()
        current = hook.ordinary_marker(self.directory)
        before = {p: p.stat().st_mtime_ns for p in self.directory.iterdir()}
        (self.root / "unrelated").write_text("new")
        (self.root / "QUALITY.md").touch()
        self.assertEqual(self.tick(expiry - 432001), "current")
        self.assertEqual(before, {p: p.stat().st_mtime_ns for p in self.directory.iterdir()})
        installer.check_protocol.assert_not_called()
        self.assertEqual(self.tick(expiry - 432000), "renewed")
        self.assertEqual(self.tick(expiry - 431999), "current")
        installer.check_protocol.assert_called_once()
        active = hook.ordinary_marker(self.directory)
        self.assertNotEqual(active["overlay_sha256"], current["overlay_sha256"])
        self.assertEqual(anchor.read_bytes(), original)
        self.assertEqual(active["source_evidence"], current["source_evidence"])
        self.assertEqual(active["launch"], current["launch"])
        with patch("time.time", return_value=expiry):
            self.assertEqual(hook.installed_ordinary(self.options, ""), self.directory)

    def test_interrupt_and_recover_after_expiry(self):
        expiry = self.enroll()
        current = hook.ordinary_marker(self.directory)
        replace = os.replace
        for step in (1, 2, 3):
            calls = []
            def interrupt(src, dst):
                calls.append(dst)
                if len(calls) == step:
                    raise OSError()
                replace(src, dst)
            with patch("os.replace", side_effect=interrupt), self.assertRaises(OSError):
                self.tick(expiry)
            self.assertEqual(hook.ordinary_marker(self.directory), current)
            with patch("time.time", return_value=expiry):
                self.assertIsNone(hook.installed_ordinary(self.options, ""))
        self.assertEqual(self.tick(expiry), "renewed")
        self.assertEqual(self.tick(expiry), "current")
        for path in self.directory.glob("*.json"):
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)

    def test_revocation_and_source_change_during_renewal(self):
        expiry = self.enroll()
        current = hook.ordinary_marker(self.directory)
        source = self.root / "QUALITY.md"
        installer.check_protocol.side_effect = lambda *a: source.write_text("changed")
        with self.assertRaisesRegex(ValueError, "confirmation_required"):
            self.tick(expiry)
        self.assertEqual(hook.ordinary_marker(self.directory), current)
        source.write_text("rules")
        anchor = self.directory / "enabled.json"
        installer.check_protocol.side_effect = lambda *a: anchor.unlink()
        with self.assertRaises(ValueError):
            self.tick(expiry)
        self.assertEqual(self.tick(expiry), "disabled")
        self.assertFalse(anchor.exists())

    def scheduled(self, now):
        _, args, options = hook.launcher()
        with patch("time.time", return_value=now), renewal.locked(self.directory):
            return installer.evaluate(vars(hook), args, options, now, self.messages.append)

    def test_retry_slots_survive_restart_and_stop_after_fifteen_minutes(self):
        self.messages = []
        first = self.enroll()
        self.ready.side_effect = ValueError("model_unavailable")
        for elapsed, next_check, count in [(0, 60, 1), (60, 300, 2), (180, 300, 2),
                                           (300, 900, 3), (900, 4500, 4), (960, 4500, 4)]:
            self.assertEqual(self.scheduled(first + elapsed), first + next_check)
            self.assertEqual(self.ready.call_count, count)
        self.assertEqual(len(self.messages), 1)
        self.assertIn("canonical delivery withheld", self.messages[0])
        self.assertIn("project", self.messages[0])
        self.ready.side_effect = None
        self.scheduled(first + 4500)
        self.assertFalse((self.directory / "maintenance.json").exists())
        self.ready.side_effect = ValueError("model_unavailable")
        self.scheduled(first + 4500 + 30 * 86400)
        self.assertEqual(len(self.messages), 2)

    def test_alternating_failures_share_retry_slots_and_warnings_across_restarts(self):
        first = self.enroll()
        state = self.directory / "maintenance.json"
        messages = []
        _, args, options = hook.launcher()
        failures = [ValueError("model_unavailable"), OSError()] * 3
        for elapsed, due, consumed in [(0, 60, 0), (60, 300, 1), (180, 300, 1),
                                       (300, 900, 2), (900, 4500, 3), (960, 4500, 3),
                                       (4500, 8100, 3), (8100, 11700, 3)]:
            worker = load("install_codex_ordinary")
            with renewal.locked(self.directory), patch.object(
                    worker, "renew", side_effect=failures[0]) as attempt:
                wake = worker.evaluate(vars(hook), args, options, first + elapsed, messages.append)
            if attempt.called:
                failures.pop(0)
            self.assertEqual(wake, first + due)
            saved = json.loads(state.read_bytes())
            self.assertEqual((saved["first"], saved["attempts"]), (first, consumed))
            if elapsed == 0:
                # Restart from the original single-reason format.
                saved.pop("warned")
                write(state, saved)
        self.assertFalse(failures)
        self.assertEqual(len(messages), 2)
        self.assertIn("model_unavailable", messages[0])
        self.assertIn("publication_failed", messages[1])

    def test_retry_cannot_approve_changed_content(self):
        self.messages = []
        first = self.enroll()
        self.ready.side_effect = ValueError("model_unavailable")
        self.scheduled(first)
        self.ready.side_effect = None
        (self.root / "QUALITY.md").write_text("private change")
        self.assertEqual(self.scheduled(first + 60), first + 3660)
        self.assertEqual(len(self.messages), 2)
        self.assertIn("confirmation_required", self.messages[-1])
        self.assertNotIn("private change", str(self.messages))
        installer.check_protocol.assert_not_called()

    def test_window_and_project_lock(self):
        self.assertEqual([renewal.renewal_due(1000000 + n, 1000000)
                          for n in (432001, 432000, 431999, -1)], [False, True, True, True])
        with renewal.locked(self.directory), renewal.locked(self.root):
            with self.assertRaises(BlockingIOError):
                with renewal.locked(self.directory):
                    self.fail("overlapping maintenance")
        with renewal.locked(self.directory):
            pass


if __name__ == "__main__":
    unittest.main()
