"""Synthetic admissions and isolated Python workers. No model or credentials."""
import copy
import hashlib
import importlib.util
import json
import multiprocessing
import os
from pathlib import Path
import runpy
import select
import shutil
import subprocess
import time
import tempfile
from types import SimpleNamespace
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


def maintenance_worker(pipe, root, options, now, mode, barrier):
    """Run one scheduler wake in a fresh interpreter, with real locks and files."""
    class Sleeping(Exception):
        pass

    def sleep(seconds):
        raise Sleeping(seconds)

    def ready():
        if mode == "offline":
            raise ValueError("model_unavailable")

    def probe(*_):
        if mode == "protocol":
            raise ValueError("cg-prompt protocol check failed (fixture)")

    def checkpoint(stage, path):
        if mode == "pause" and path.name != "maintenance.json":
            pipe.send((stage, path.name))
            if not pipe.poll(20) or pipe.recv() != "continue":
                raise TimeoutError("publication barrier")

    replace = os.replace

    def publish(source, destination):
        checkpoint("before", destination)
        replace(source, destination)
        checkpoint("after", destination)

    hook.ROOT = installer.ROOT = root
    hook.launcher = lambda: (root / "cg", ["--admission", options["--admission"]], options)
    installer.runpy = SimpleNamespace(run_path=lambda path: (
        vars(hook) if Path(path).name == "codex_gateway_hook.py" else vars(renewal)))
    hook.time = installer.time = SimpleNamespace(time=lambda: now, sleep=sleep)
    messages = []
    with pipe, patch.object(installer, "check_ready", side_effect=ready) as health, \
            patch.object(installer, "check_protocol", side_effect=probe) as protocol, \
            patch.object(installer, "print", lambda text, **_: messages.append(text), create=True), \
            patch("os.replace", side_effect=publish):
        try:
            if barrier is not None:
                barrier.wait()
            installer.maintain()
        except Sleeping as sleeping:
            pipe.send((sleeping.args[0], health.call_count, protocol.call_count, messages))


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

    def worker(self, now, mode, *, root=None, options=None, barrier=None):
        context = multiprocessing.get_context("spawn")
        parent, child = context.Pipe()
        process = context.Process(target=maintenance_worker,
                                  args=(child, root or self.root, options or self.options, now, mode, barrier))
        process.start()
        child.close()

        def cleanup():
            parent.close()
            if process.is_alive():
                process.kill()
            process.join(5)
            process.close()

        self.addCleanup(cleanup)
        return process, parent

    def receive(self, pipe):
        self.assertTrue(pipe.poll(10), "maintenance worker did not reach checkpoint")
        return pipe.recv()

    def wake(self, now, mode="normal"):
        process, pipe = self.worker(now, mode)
        result = self.receive(pipe)
        process.join(5)
        self.assertEqual(process.exitcode, 0)
        return result

    def selected(self, now):
        snapshot = {}
        with patch("time.time", return_value=now):
            if hook.installed_ordinary(self.options, "", snapshot=snapshot) is None:
                return None
        marker, overlay = snapshot["marker"], snapshot["overlay"]
        self.assertEqual(marker["overlay_sha256"], installer.digest(overlay))
        return marker

    def test_competing_scheduler_crash_and_restart_publish_once(self):
        now = self.enroll() - 432000
        old = self.selected(now)
        active = "active-" + old["enrollment"] + ".json"
        worker, pipe = self.worker(now, "pause")
        stage, overlay = self.receive(pipe)
        self.assertEqual(stage, "before")
        self.assertTrue(overlay.startswith("overlay-"))
        self.assertEqual(self.wake(now), (60, 0, 0, []))
        for expected in [("after", overlay), ("before", Path(active).with_suffix(".previous").name),
                         ("after", Path(active).with_suffix(".previous").name), ("before", active)]:
            pipe.send("continue")
            self.assertEqual(self.receive(pipe), expected)
            self.assertEqual(self.selected(now), old)
        worker.kill()
        worker.join(5)
        self.assertLess(worker.exitcode, 0)
        self.assertEqual(self.selected(now), old)
        restarted, pipe = self.worker(now + 60, "pause")
        for _ in range(6):
            stage, name = self.receive(pipe)
            if (stage, name) == ("after", active):
                break
            self.assertEqual(self.selected(now + 60), old)
            pipe.send("continue")
        self.assertEqual((stage, name), ("after", active))
        current = self.selected(now + 60)
        self.assertNotEqual(current["overlay_sha256"], old["overlay_sha256"])
        self.assertEqual(current["enrollment"], old["enrollment"])
        self.assertEqual(current["source_evidence"], old["source_evidence"])
        # A crash after the switch must not cause a second publication either.
        restarted.kill()
        restarted.join(5)
        self.assertLess(restarted.exitcode, 0)
        self.assertEqual(self.wake(now + 120), (3600, 0, 0, []))
        self.assertEqual(self.selected(now + 120), current)

    def test_disabled_during_publication_stays_disabled_across_restart(self):
        now = self.enroll() - 431999
        old = self.selected(now)
        worker, pipe = self.worker(now, "pause")
        self.assertEqual(self.receive(pipe)[0], "before")
        (self.directory / "enabled.json").unlink()
        for _ in range(4):
            pipe.send("continue")
            result = self.receive(pipe)
        worker.join(5)
        self.assertEqual(worker.exitcode, 0)
        self.assertEqual(result[:3], (3600, 1, 1))
        self.assertIsNone(self.selected(now))
        self.assertEqual(self.wake(now + 60), (3600, 0, 0, []))
        self.assertFalse((self.directory / "enabled.json").exists())
        active = self.directory / ("active-" + old["enrollment"] + ".json")
        self.assertEqual(json.loads(active.read_bytes()), old)

    def test_expired_after_downtime_requires_successful_retry_before_delivery(self):
        first = self.enroll() + 86400
        state = self.directory / "maintenance.json"
        self.assertIsNone(self.selected(first))
        for elapsed, wait, attempts, probes in [(0, 60, 0, 0), (60, 240, 1, 1),
                                                 (180, 120, 1, 0)]:
            result = self.wake(first + elapsed, "offline" if elapsed == 0 else "protocol")
            self.assertEqual(result[:3], (wait, int(elapsed != 180), probes))
            self.assertEqual(len(result[3]), int(elapsed != 180))
            saved = json.loads(state.read_bytes())
            self.assertEqual((saved["first"], saved["attempts"]), (first, attempts))
            self.assertIsNone(self.selected(first + elapsed))
        self.assertEqual(self.wake(first + 300), (3600, 1, 1, []))
        self.assertFalse(state.exists())
        self.assertIsNotNone(self.selected(first + 300))
        self.assertEqual(self.wake(first + 900), (3600, 0, 0, []))
        self.assertEqual(len(self.wake(first + 300 + 30 * 86400, "offline")[3]), 1)

    def test_persistent_failure_keeps_absolute_deadlines_between_processes(self):
        first = self.enroll()
        for elapsed, wait, calls in [(0, 60, 1), (60, 240, 1), (180, 120, 0),
                                     (300, 600, 1), (900, 3600, 1), (960, 3540, 0)]:
            result = self.wake(first + elapsed, "offline")
            self.assertEqual(result[:3], (wait, calls, 0))
            self.assertEqual(len(result[3]), int(elapsed == 0))

    def test_scheduler_detects_uncommitted_evidence_outside_the_window(self):
        now = self.enroll() - 432001
        current = self.selected(now)
        self.assertEqual(self.wake(now), (3600, 0, 0, []))
        (self.root / "QUALITY.md").write_text("PRIVATE_CANARY")
        wait, health, probes, messages = self.wake(now)
        self.assertEqual((wait, health, probes), (3600, 0, 0))
        self.assertEqual(len(messages), 1)
        self.assertIn("confirmation_required", messages[0])
        self.assertNotIn("PRIVATE_CANARY", messages[0])
        self.assertEqual(hook.ordinary_marker(self.directory), current)

    def test_outside_window_git_and_timestamp_changes_leave_both_projects_untouched(self):
        private = self.root.parent / "second"
        private.mkdir(mode=0o700)
        other = private / "control"
        base = private / "admission.json"
        write(base, dict(mappings=[fixture(other)]))
        directory = private / "ordinary"
        directory.mkdir(mode=0o700)
        (directory / "state").mkdir(mode=0o700)
        write(directory / "state/registry.json", self.registry_data)
        for name in ("token", "cg-prompt"):
            write(directory / name, {})
        (other / "schemas").mkdir()
        (other / "schemas/artifact-inspection-output.schema.json").write_text("{}")
        options = dict(self.options, **{"--admission": str(base), "--project": "control"})
        with patch.object(installer, "ROOT", other), patch.object(hook, "ROOT", other), \
                patch("time.time", return_value=1000000), \
                patch.object(hook, "launcher", return_value=(other / "cg", [], options)):
            installer._install(vars(hook), [], options, directory, base, vars(renewal), False, True)

        def git(*args):
            subprocess.run(["git", "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
                            *args], cwd=self.root, env={"PATH": os.defpath, "HOME": str(private),
                            "GIT_CONFIG_NOSYSTEM": "1"}, check=True, timeout=10)

        def files():
            return {path: (path.read_bytes(), path.stat().st_mtime_ns)
                    for folder in (self.directory, directory)
                    for path in folder.rglob("*") if path.is_file()}

        def unchanged():
            barrier = multiprocessing.get_context("spawn").Barrier(3, timeout=10)
            workers = [self.worker(now, "normal", barrier=barrier) for _ in range(2)]
            workers.append(self.worker(now, "normal", root=other, options=options, barrier=barrier))
            waits = []
            for process, pipe in workers:
                wait, health, probes, messages = self.receive(pipe)
                self.assertEqual((health, probes, messages), (0, 0, []))
                waits.append(wait)
                process.join(5)
                self.assertEqual(process.exitcode, 0)
            self.assertEqual(waits[2], 3600)
            self.assertIn(3600, waits[:2])
            self.assertTrue(set(waits) <= {60, 3600})
            self.assertEqual(files(), before)

        git("init", "-q")
        unrelated = self.root / "unrelated.rs"
        unrelated.write_text("fn example() {}")
        git("add", "unrelated.rs")
        git("commit", "-qm", "baseline")
        now = self.enroll() - 432001
        before = files()
        unrelated.write_text("fn changed() {}")
        unchanged()
        unrelated.write_text("fn example() {}")
        git("commit", "-q", "--allow-empty", "-m", "fixture")
        unchanged()
        path = self.root / "QUALITY.md"
        stamp = path.stat()
        os.utime(path, ns=(stamp.st_atime_ns, stamp.st_mtime_ns - 2_000_000_000))
        self.assertNotEqual(path.stat().st_mtime_ns, stamp.st_mtime_ns)
        unchanged()
        marker = self.selected(now)
        self.assertEqual(self.wake(now + 1), (3600, 1, 1, []))
        renewed = self.selected(now + 1)
        self.assertNotEqual(renewed["overlay_sha256"], marker["overlay_sha256"])
        self.assertEqual(renewed["source_evidence"], marker["source_evidence"])
        self.assertEqual(renewed["enrollment"], marker["enrollment"])
        control = {k: v for k, v in before.items() if directory in k.parents}
        self.assertEqual({k: v for k, v in files().items() if directory in k.parents}, control)

    def launch_maintenance(self, *, changed):
        # Exercise the shipped entry point on a disposable project. The isolated
        # network makes the ready probe fail even if a real service is running.
        scripts = self.root / "scripts"
        scripts.mkdir()
        for name in ("install_codex_ordinary.py", "codex_gateway_hook.py", "profile_renewal.py"):
            shutil.copyfile(ROOT / "scripts" / name, scripts / name)
        self.options.update({"--cwd": str(self.root), "--repository": str(self.root)})
        options = self.options
        args = ["-i", str(self.root / "cg-mcp")]
        for pair in options.items():
            args.extend(pair)
        config = self.root / ".codex/config.toml"
        config.parent.mkdir()
        config.write_text('[mcp_servers.cognitive_gateway]\ncommand="/usr/bin/env"\nargs=' + json.dumps(args))
        env = {"PATH": os.defpath, "HOME": str(self.root.parent), "GIT_CONFIG_NOSYSTEM": "1"}

        def git(*args):
            return subprocess.check_output(
                ["git", "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid", *args],
                cwd=self.root, env=env, timeout=10)

        git("init", "-q")
        git("add", "QUALITY.md", renewal.SOURCES["process"])
        git("commit", "-qm", "enrolled")
        head = git("rev-parse", "HEAD")
        now = int(time.time())
        with patch("time.time", return_value=now if changed else now - 25 * 86400):
            self.install()
        current = self.selected(now)
        self.assertIsNotNone(current)
        actual = runpy.run_path(str(scripts / "codex_gateway_hook.py"))
        self.assertEqual(actual["launcher"]()[2], options)
        self.assertEqual(actual["installed_ordinary"](options, ""), self.directory)
        incident = self.directory / "maintenance.json"
        self.assertFalse(incident.exists())
        if changed:
            (self.root / "QUALITY.md").write_text("PRIVATE_CANARY")
        base = str(self.root.parent)
        command = ["bwrap", "--unshare-net", "--die-with-parent", "--ro-bind", "/usr", "/usr",
                   "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
                   "--dev", "/dev", "--proc", "/proc", "--bind", base, base, "--chdir", str(self.root),
                   "/usr/bin/python3", "-IB", str(scripts / "install_codex_ordinary.py"), "--maintain"]
        with subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
            try:
                self.assertTrue(select.select([child.stdout], [], [], 10)[0], "no maintenance warning")
                warning = child.stdout.readline().decode()
            finally:
                child.terminate()
                try:
                    child.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=3)
        reason = "confirmation_required" if changed else "model_unavailable"
        self.assertIn(f'CG project "project" ordinary {reason},', warning)
        self.assertNotIn("PRIVATE_CANARY", warning)
        self.assertEqual(json.loads(incident.read_text())["reason"], reason)
        self.assertEqual(hook.ordinary_marker(self.directory), current)
        self.assertEqual(git("rev-parse", "HEAD"), head)

    @unittest.skipUnless(os.environ.get("CG_TEST_MAINTENANCE_CLI") == "1", "requires isolated Bubblewrap")
    def test_maintain_cli_revalidates_uncommitted_source(self):
        self.launch_maintenance(changed=True)

    @unittest.skipUnless(os.environ.get("CG_TEST_MAINTENANCE_CLI") == "1", "requires isolated Bubblewrap")
    def test_maintain_cli_attempts_due_renewal_without_commit(self):
        self.launch_maintenance(changed=False)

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
