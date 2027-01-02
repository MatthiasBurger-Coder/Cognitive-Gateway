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
            return gate.decide(self.results, quality, self.policy, self.today)[1]

    def test_toolchain_contract(self):
        self.assertTrue(gate.toolchain_contract(ROOT))
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["member"]\n[workspace.package]\n',
                encoding="utf-8")
            channel = root / "rust-toolchain.toml"
            channel.write_text('[toolchain]\nchannel = "stable"\n', encoding="utf-8")
            docker = root / "Dockerfile"
            docker.write_text("FROM rust:latest AS builder\n", encoding="utf-8")
            (root / "member").mkdir()
            member = root / "member/Cargo.toml"
            member.write_text("[package]\n", encoding="utf-8")
            readme = root / "README.md"
            readme.write_text("With Rust 1.85 or newer", encoding="utf-8")
            self.assertFalse(gate.toolchain_contract(root))
            readme.write_text("Install latest stable Rust", encoding="utf-8")
            self.assertTrue(gate.toolchain_contract(root))
            channel.write_text('[toolchain]\nchannel = "1.100.0"\n', encoding="utf-8")
            self.assertFalse(gate.toolchain_contract(root))
            channel.write_text('[toolchain]\nchannel = "stable"\n', encoding="utf-8")
            docker.write_text("FROM rust:1.100.0-slim AS builder\n", encoding="utf-8")
            self.assertFalse(gate.toolchain_contract(root))
            docker.write_text("FROM rust:latest AS builder\n", encoding="utf-8")
            member.write_text('[package]\nrust-version = "1.85"\n', encoding="utf-8")
            self.assertFalse(gate.toolchain_contract(root))

            member.write_text("[package]\n", encoding="utf-8")
            with (root / "Cargo.toml").open("a", encoding="utf-8") as manifest:
                manifest.write('rust-version = "1.85"\n')
            self.assertFalse(gate.toolchain_contract(root))

    def test_local_build_uses_stable(self):
        with (patch.dict(gate.os.environ, {}, clear=True),
              patch.object(gate.subprocess, "run") as build):
            self.assertEqual(gate.toolchain_builds(), {"stable": True})
            build.assert_called_once_with(["cargo", "+stable", "build", "--locked", "--workspace"],
                                          timeout=1200, check=True)

    def test_missing_ci_job_cannot_validate_toolchain(self):
        with patch.dict(gate.os.environ, {"GITHUB_ACTIONS": "true"}, clear=True):
            self.assertEqual(gate.toolchain_builds(), {"stable": False})
            gate.os.environ["STABLE_BUILD"] = "skipped"
            self.assertEqual(gate.toolchain_builds(), {"stable": False})
            gate.os.environ["STABLE_BUILD"] = "success"
            self.assertEqual(gate.toolchain_builds(), {"stable": True})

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
                if row[5] == "local_mcp":
                    name += "-disclosure"
                self.policy["owners"][name] = "reviewer"
                self.policy["waivers"][name] = self.record
                previous = self.results.pop(row[6])
                self.assertIn(name, self.evaluate())
                self.results[row[6]] = previous

    def test_disclosure_requires_both_hard_01_controls(self):
        test = "hostile_diagnostics_isolate_concurrent_projects_across_all_outputs"
        corpus = "hardening_corpus_covers_variations_malformed_payloads_and_aggregate_limits"
        self.assertIn(corpus, self.results)
        self.assertIn(test, self.results)
        self.assertEqual(gate.command("local_mcp", [test]), [
            "cargo", "test", "--locked", "-p", "gateway-daemon", "--test", "local_mcp", "--", test])
        with patch.object(gate.subprocess, "run") as run:
            for status, code in (("ignored", 0), ("ok", 1), ("ok", 0)):
                run.return_value.returncode = code
                run.return_value.stdout = f"test diagnostic_disclosure::{test} ... {status}"
                self.results[test] = gate.regressions()[test]
                expected = [] if status == "ok" and code == 0 else ["HARD-01-disclosure"]
                self.assertEqual(self.evaluate(), expected)
        self.results.pop(corpus)
        self.assertEqual(self.evaluate(), ["HARD-01"])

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
              patch.object(gate.os, "environ", {})):
            policy = Path("docs/rc1-policy.json")
            policy.parent.mkdir()
            policy.write_text(json.dumps(self.policy), encoding="utf-8")
            Path("Cargo.toml").write_bytes((ROOT / "Cargo.toml").read_bytes())
            builds.return_value = {"stable": True}
            report = Path(directory) / "rc1.json"
            args = ["rc1", "--quality", "success", "--run", "fixture", "--output", str(report)]
            with patch.object(gate.sys, "argv", args):
                builds.return_value["stable"] = False
                self.assertEqual(gate.main(), 1)
                data = json.loads(report.read_text(encoding="utf-8"))
                self.assertEqual(data["regressions"], ["HARD-18"])
                builds.return_value["stable"] = True
                self.assertEqual(gate.main(), 0)
                args.append("--release")
                self.assertEqual(gate.main(), 0)
                self.results.pop("test_bind")
                self.assertEqual(gate.main(), 1)
            data = json.loads(report.read_text(encoding="utf-8"))
            self.assertEqual(data["decision"], "BLOCK")
            self.assertEqual(data["mode"], "release")
            self.assertIn("HARD-17-bind", data["blockers"])
            self.assertNotIn("HARD-08", data["blockers"])
            self.assertEqual(data["regressions"], ["HARD-17-bind"])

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
        self.assertEqual(self.evaluate(), [])
        for name in ("bind", "threads", "lock", "status"):
            self.results["test_" + name] = False
            self.assertEqual(self.evaluate(), ["HARD-17-" + name])
            self.results["test_" + name] = True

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
