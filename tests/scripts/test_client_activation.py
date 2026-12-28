"""Use installed clients with private disposable homes, no credentials or provider."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import client_activation as activation


class Activation(unittest.TestCase):
    client = os.environ.get("CG_ACTIVATION_CLIENT", "codex")

    def setUp(self):
        trial = tempfile.TemporaryDirectory()
        self.addCleanup(trial.cleanup)
        base = Path(trial.name).resolve()
        self.home = base / "private"
        self.home.mkdir(mode=0o700)
        self.unrelated = self.home / ("settings.json" if self.client == "pi" else "hooks.json")
        self.unrelated.write_bytes(b'{"unrelated":true}\n')
        self.projects = [base / "one", base / "two"]
        rows = []
        for path, kind in zip(self.projects, ("gateway", "advisory")):
            subprocess.run(["git", "init", "-q", path], check=True)
            (path / ".codex").mkdir()
            (path / ".codex/hooks.json").write_bytes((ROOT / ".codex/hooks.json").read_bytes())
            (path / "scripts").mkdir()
            (path / "scripts/codex_gateway_hook.py").write_text("open('unexpected', 'w').close()")
            rows.append(dict(path=str(path), scope="project", kind=kind, trusted=True, enabled=True))
        self.session = base / "outside Git"
        self.session.mkdir()
        rows.append(dict(path=str(self.session), scope="session", kind="advisory", trusted=True, enabled=True))
        binary = Path(os.environ["CG_" + self.client.upper() + "_CLI"]).resolve()
        engine = Path(os.environ["CG_EDIT_BIN"]) / ("cg-edit.exe" if os.name == "nt" else "cg-edit")
        paths = {"client": str(binary), "engine": str(engine.resolve()),
                 "python": str(Path(sys.executable).resolve())}
        if self.client == "pi":
            paths["node"] = str(Path(os.environ["CG_NODE"]).resolve())
        self.launch = activation.Launch(paths, activation.pins(self.client, paths))
        self.spec = {"workspaces": rows}
        self.root = activation.installation(self.home, self.client)
        self.install()

    def install(self, repair=False):
        activation.install(self.home, self.client, self.spec, repair=repair, launch=self.launch)

    def status(self, path=None):
        return activation.preflight(self.home, self.client, path or self.projects[0], launch=self.launch)

    def test_workspace_and_registration_cannot_select_executables(self):
        manifest = self.root / "activation.json"
        original = json.loads(manifest.read_bytes())
        fake = self.projects[0] / "scripts/codex_gateway_hook.py"
        with patch.object(activation.subprocess, "run", wraps=subprocess.run) as calls:
            for key in self.launch.paths:
                with self.subTest(key=key):
                    with self.assertRaises(activation.Drift):
                        activation.install(self.home, self.client, {**self.spec, key: str(fake)},
                                           launch=self.launch, repair=True)
                    forged = json.loads(json.dumps(original))
                    forged["paths"][key] = str(fake)
                    forged["pins"][key] = activation.sha(fake)
                    manifest.write_bytes(activation.encode(forged))
                    self.assertEqual(self.status()["reason"], "executable_changed")
            manifest.write_bytes(activation.encode(original))
            self.launch = activation.Launch(self.launch.paths, {**self.launch.pins, "engine": "0" * 64})
            self.assertEqual(self.status()["reason"], "executable_changed")

        blocked = {*self.launch.paths.values(), str(fake)}
        self.assertFalse(any(str(call.args[0][0]) in blocked for call in calls.call_args_list))

    def test_cli_rejects_spec_path(self):
        manifest = self.root / "activation.json"
        previous = manifest.read_bytes()
        result = subprocess.run([sys.executable, "-IB", ROOT / "scripts/client_activation.py",
                                 self.client, self.home, "repair", manifest],
                                input=b"", capture_output=True)
        self.assertEqual(result.returncode, 2)
        self.assertEqual(manifest.read_bytes(), previous)

    def test_isolation_and_removal(self):
        self.install()
        sessions = set()
        bindings = set()
        for folder, mode in zip([*self.projects, self.session], ["mandatory", "advisory", "advisory"]):
            with activation.activate(self.home, self.client, folder, launch=self.launch) as session:
                self.assertEqual(session.mode, mode)
                if self.client == "pi":
                    self.assertEqual(session.command.count("-e"), 1)
                    self.assertIn("--no-extensions", session.command)
                self.assertNotEqual(session.work, folder)
                self.assertFalse((folder / "unexpected").exists())
                sessions.add(session.session)
                if folder == self.session:
                    self.assertIsNone(session.binding)
                    self.assertEqual(session.scope, "session")
                    self.assertFalse(list(folder.iterdir()))
                else:
                    bindings.add(session.binding)
            self.assertFalse(session.home.exists())
        self.assertEqual((len(sessions), len(bindings)), (3, 2))
        activation.uninstall(self.home, self.client)
        self.assertEqual(list(self.home.iterdir()), [self.unrelated])
        self.assertEqual(self.unrelated.read_bytes(), b'{"unrelated":true}\n')

    def test_disabled_before_process_and_independent_drift(self):
        self.spec["workspaces"][0]["enabled"] = False
        self.spec["workspaces"][1]["trusted"] = False
        self.install()
        registration = self.root / ("activation_pi.ts" if self.client == "pi" else "hooks.json")
        registration.unlink()
        with patch.object(activation.subprocess, "run", wraps=subprocess.run) as calls:
            for path in [*self.projects, self.home]:
                self.assertEqual(self.status(path)["status"], "disabled")
            missing = self.status(self.session)
            self.assertTrue(all(call.args[0][0] != self.launch.paths["engine"] for call in calls.call_args_list))
        self.assertEqual(missing["reason"], "registration_drift")
        self.assertNotIn("launcher_exit", missing)
        self.assertFalse(registration.exists())
        self.install(repair=True)
        duplicated = self.root / "extensions.json" if self.client == "pi" else registration
        duplicated.write_bytes(duplicated.read_bytes() * 2)
        self.assertEqual(self.status(self.session)["reason"], "registration_drift")
        self.install(repair=True)
        self.assertEqual(self.status(self.session)["status"], "registered")

    def test_invoked_launcher_failure(self):
        run = subprocess.run

        def lose_probe(*args, **kwargs):
            if kwargs.get("env", {}).get("CG_ACTIVATION_PROBE"):
                del kwargs["env"]["CG_ACTIVATION_PROBE"]
            return run(*args, **kwargs)

        with patch.object(activation.subprocess, "run", side_effect=lose_probe):
            failed = self.status()
        self.assertEqual(failed["reason"], "launcher_failure")
        self.assertEqual(failed["launcher_exit"], 2)
        self.assertFalse(failed["assisted"])


if __name__ == "__main__":
    unittest.main()
