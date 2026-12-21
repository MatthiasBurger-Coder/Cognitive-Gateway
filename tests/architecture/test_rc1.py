"""Mutation tests for the RC1 decision and evidence parser."""
import importlib.util
import json
import tempfile
import unittest
from contextlib import chdir
from datetime import date
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("rc1", ROOT / "tests/scripts/rc1.py")
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


class ReleaseGate(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch("builtins.print"))
        self.results = {row[6]: True for row in gate.MATRIX}
        self.policy = {"owners": {}, "waivers": {}}
        self.record = dict(owner="reviewer", approved="2026-12-01", expires="2027-01-01",
                           controls="Restrict ingress to trusted clients",
                           approval=gate.REPO+"/pull/123#pullrequestreview-456")
        self.today = date(2026, 12, 21)

    def evaluate(self, quality=True):
        with (patch.object(gate, "implementation", return_value="a"*40),
              patch.object(gate, "approved", side_effect=lambda key, r: r["approval"] == self.record["approval"])):
            return gate.decide(self.results, quality, {}, self.policy, self.today)[1]

    def test_toolchain_contract(self):
        self.assertTrue(gate.toolchain_contract(ROOT))
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["member"]\n[workspace.package]\nrust-version = "1.100.1"\n',
                encoding="utf-8")
            channel = root / "rust-toolchain.toml"
            channel.write_text('[toolchain]\nchannel = "1.100.1"\n', encoding="utf-8")
            docker = root / "Dockerfile"
            docker.write_text("FROM rust:1.100.1-slim AS builder\n", encoding="utf-8")
            (root / "member").mkdir()
            member = root / "member/Cargo.toml"
            member.write_text("[package]\nrust-version.workspace = true\n", encoding="utf-8")
            readme = root / "README.md"
            readme.write_text("With Rust 1.85 or newer", encoding="utf-8")
            self.assertFalse(gate.toolchain_contract(root))
            readme.write_text("With Rust 1.100.1 or newer", encoding="utf-8")
            self.assertTrue(gate.toolchain_contract(root))
            channel.write_text('[toolchain]\nchannel = "1.100.0"\n', encoding="utf-8")
            self.assertFalse(gate.toolchain_contract(root))
            channel.write_text('[toolchain]\nchannel = "1.100.1"\n', encoding="utf-8")
            docker.write_text("FROM rust:1.100.0-slim AS builder\n", encoding="utf-8")
            self.assertFalse(gate.toolchain_contract(root))
            docker.write_text("FROM rust:1.100.1-slim AS builder\n", encoding="utf-8")
            member.write_text('[package]\nrust-version = "1.85"\n', encoding="utf-8")
            self.assertFalse(gate.toolchain_contract(root))

    def test_new_stable_requires_a_minimum_version_update(self):
        with (patch.object(gate, "msrv", return_value="1.100.1"),
              patch.dict(gate.os.environ, {}, clear=True),
              patch.object(gate.subprocess, "check_output", side_effect=["rustc 1.100.1", "rustc 1.100.2"]),
              patch.object(gate.subprocess, "run") as build):
            self.assertEqual(gate.toolchain_builds(), {"1.100.1": True, "stable": False})
            build.assert_called_once()

    def test_missing_ci_job_cannot_validate_toolchain(self):
        with (patch.object(gate, "msrv", return_value="1.100.1"),
              patch.dict(gate.os.environ, {"GITHUB_ACTIONS": "true"}, clear=True)):
            self.assertEqual(gate.toolchain_builds(), {"1.100.1": False, "stable": False})
            gate.os.environ.update(MSRV_BUILD="success", STABLE_BUILD="skipped")
            self.assertEqual(gate.toolchain_builds(), {"1.100.1": True, "stable": False})
            gate.os.environ["STABLE_BUILD"] = "success"
            self.assertEqual(gate.toolchain_builds(), {"1.100.1": True, "stable": True})

    def test_false_green(self):
        for text in ("running 0 tests", "test x::foo ... ignored", "test x::foo ... FAILED",
                     "test x::other_foo ... ok", "foo (case) ... skipped"):
            self.assertFalse(gate.passed(text, "foo"))
        self.assertTrue(gate.passed("test x::foo ... ok", "foo"))
        self.assertTrue(gate.passed("foo (case) ... ok", "foo"))
        self.assertIn("quality", self.evaluate(False))
        self.assertIn("HARD-07", self.evaluate(False))
        for row in gate.MATRIX:
            if row[1] == 0:
                name = f"HARD-{row[0]-306:02}"
                self.policy["owners"][name] = "reviewer"
                self.policy["waivers"][name] = self.record
                self.results.pop(row[6])
                self.assertIn(name, self.evaluate())

    def test_approval_is_verified(self):
        with patch.object(gate.subprocess, "run") as api:
            api.return_value.returncode = 0
            api.return_value.stdout = b'{"state":"APPROVED","submitted_at":"2026-12-01T12:00:00Z","user":{"login":"reviewer"},"body":"RC1 full HARD-08 2027-01-01 Restrict ingress to trusted clients"}'
            self.assertTrue(gate.approved("HARD-08", self.record))
            self.assertFalse(gate.approved("HARD-17-bind", self.record))
            self.assertFalse(gate.approved("HARD-08", {**self.record, "owner": "other"}))
            api.return_value.returncode = 1
            self.assertFalse(gate.approved("HARD-08", self.record))

    def test_release_exit_and_log(self):
        with (tempfile.TemporaryDirectory() as directory,
              chdir(directory),
              patch.object(gate, "implementation", return_value="a"*40),
              patch.object(gate, "regressions", side_effect=self.results.copy),
              patch.object(gate, "git", return_value="a"*40),
              patch.object(gate, "toolchain_builds") as builds,
              patch.object(gate, "toolchain_contract", return_value=True),
              patch.object(gate, "probes", return_value={}),
              patch.object(gate.os, "environ", {})):
            policy = Path("docs/rc1-policy.json")
            policy.parent.mkdir()
            policy.write_text(json.dumps(self.policy), encoding="utf-8")
            Path("Cargo.toml").write_bytes((ROOT / "Cargo.toml").read_bytes())
            builds.return_value = {gate.msrv(): True, "stable": True}
            report = Path(directory) / "rc1.json"
            args = ["rc1", "--quality", "success", "--run", "fixture", "--output", str(report)]
            with patch.object(gate.sys, "argv", args):
                for failed in (gate.msrv(), "stable"):
                    with self.subTest(failed=failed):
                        builds.return_value[failed] = False
                        self.assertEqual(gate.main(), 1)
                        data = json.loads(report.read_text(encoding="utf-8"))
                        self.assertEqual(data["regressions"], ["HARD-18"])
                        builds.return_value[failed] = True
                self.assertEqual(gate.main(), 0)
                args.append("--release")
                self.assertEqual(gate.main(), 1)
            data = json.loads(report.read_text(encoding="utf-8"))
            self.assertEqual(data["decision"], "BLOCK")
            self.assertEqual(data["mode"], "release")
            self.assertIn("HARD-17-bind", data["blockers"])
            self.assertNotIn("HARD-08", data["blockers"])
            self.assertEqual(data["regressions"], [])

    def test_failed_process_cannot_supply_positive_evidence(self):
        with patch.object(gate.subprocess, "run") as run:
            run.return_value.returncode = 1
            run.return_value.stdout = "test x::bounded_inference_under_load ... ok"
            self.assertFalse(gate.regressions()["bounded_inference_under_load"])

    def test_inventory_and_default_denial(self):
        self.assertEqual({row[0] for row in gate.MATRIX}, {*range(307, 323), 365, 381})
        self.assertEqual(len(self.results), len(gate.MATRIX))
        for issue, priority, *_ in gate.MATRIX:
            if issue in (307, 308, 309, 322):
                self.assertEqual(priority, 0)
            elif issue in (310, 311, 312, 313, 314, 315, 317, 365):
                self.assertEqual(priority, 1)
        self.assertCountEqual(self.evaluate(), ["HARD-17-bind", "HARD-17-threads",
                                                "HARD-17-lock", "HARD-17-status"])

    def test_waivers_are_scoped_and_expire(self):
        # Exercise the P1 waiver path with missing manifest evidence.
        self.results.pop("authenticated_manifest_evidence_rejects_rewrites_replay_and_retired_keys")
        keys = self.evaluate()
        self.assertIn("HARD-08", keys)
        for key in keys:
            self.policy["owners"][key] = "reviewer"
            self.policy["waivers"][key] = self.record
        self.assertEqual(self.evaluate(), [])
        for change in (dict(owner="someone"), dict(expires="2026-12-21"), dict(controls=" "),
                       dict(approved="2026-12-22"), dict(expires="never"), dict(approval="ok"),
                       dict(expires="2026-11-01")):
            self.policy["waivers"]["HARD-08"] = {**self.record, **change}
            self.assertEqual(self.evaluate(), ["HARD-08"])
        self.policy["owners"].clear()
        self.assertEqual(self.evaluate(), keys)


if __name__ == "__main__":
    unittest.main()
