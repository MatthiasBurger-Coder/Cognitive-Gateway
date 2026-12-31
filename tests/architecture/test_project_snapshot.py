"""#478 task-start and restart scenarios using real Git and private Linux storage."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import project_snapshot as facts
from local_admission import locked_store

PUBLISHER = ROOT / "scripts/publish-local-project-facts.py"


@unittest.skipUnless(sys.platform == "linux", "Private admissions require Linux")
class ProjectSnapshotTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.store = self.root / "store"
        self.store.mkdir()
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.git("init", "-q", "-b", "base")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "test@example.invalid")
        self.app = self.repo / facts.APP
        self.tests = self.app.parent / "tests"
        self.tests.mkdir(parents=True)
        self.other = self.repo / "crates/gateway-cgsl/Cargo.toml"
        self.other.parent.mkdir()
        self.other.write_text('[package]\nname="gateway-cgsl"\n')
        (self.repo / "Cargo.toml").write_text(
            '[workspace]\nmembers=["crates/gateway-application","crates/gateway-cgsl"]\n')
        self.app.write_text('[package]\nname="gateway-application"\n[dev-dependencies]\n'
                            'gateway-cgsl={path="../gateway-cgsl"}\n')
        (self.tests / "one.rs").write_text("never copy this")
        (self.tests / "two.rs").touch()
        self.initial = self.commit()
        self.seed = self.root / "seed"
        self.seed.touch(mode=0o600)
        self.bind(self.repo)
        self.sequence = 0

    def bind(self, repo, project="p"):
        config = json.loads((ROOT / "examples/codex-local/admission.example.json").read_text())
        self.mapping, = config["mappings"]
        self.mapping.update(repository=str(repo), session_id="task")
        self.mapping["scope"]["project_id"] = project
        self.seed.write_text(json.dumps(config))

    def git(self, *args):
        return subprocess.check_output(["git", "-C", self.repo, *args], text=True).strip()

    def commit(self):
        self.git("add", ".")
        self.git("-c", "commit.gpgSign=false", "commit", "-qm", "snapshot")
        return self.git("rev-parse", "HEAD")

    def publish(self, mode="--refresh", expected="current", source=None, count=4):
        self.sequence += 1
        path = self.root / str(self.sequence)
        result = subprocess.run(
            [sys.executable, "-B", PUBLISHER, "--repository", self.mapping["repository"],
             "--session", "task", "--admission", source or self.seed, mode,
             "--store", self.store, "--output", path], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0 if expected == "current" else 2, result.stderr)
        receipt = json.loads(result.stdout)
        self.assertEqual(receipt["freshness"], expected)
        if expected != "current":
            self.assertFalse(path.exists())
            return
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        resources = json.loads(path.read_text())["mappings"][0]["resources"]
        self.assertEqual(len(resources), count)
        for resource in resources:
            ref = resource["reference"]
            self.assertEqual(ref["revision"], receipt["revision"])
            self.assertEqual(resource["scope"], self.mapping["scope"])
            doc = json.dumps(resource["document"], sort_keys=True, separators=(",", ":")).encode()
            self.assertEqual(ref["digest"], "sha256:" + hashlib.sha256(doc).hexdigest())
            self.assertEqual(resource["provenance"][0]["freshness"], "current")
        return receipt, path

    def test_tsw_test_roots_are_scoped_and_rebuilt_across_layouts(self):
        _, cargo = self.publish()
        toml = self.repo / "Cargo.toml"
        original = toml.read_bytes()
        toml.unlink()
        (self.repo / "pyproject.toml").write_text(
            '[project]\nname="tiny-swarm-world"\n[tool.setuptools.package-dir]\n'
            'tiny_swarm_world="modules/tsw_core/src"\ntsw_core="modules/tsw_core"\n')
        roots = ["modules/tsw_core/tests", "modules/tsw_native_linux/tests"]
        config = self.repo / "pytest.ini"
        config.write_text("[pytest]\ntestpaths = " + " ".join(roots) + "\n")
        for root in roots:
            nested = self.repo / root / "nested"
            nested.mkdir(parents=True)
            (nested / "test_read.py").write_text("never copy this")
            (nested / "test_credentials.py").touch()
        self.commit()
        first, published = self.publish(source=cargo, count=1)
        self.assertEqual(self.publish("--current", count=1)[0], first)
        with locked_store(self.store, writer=False) as save:
            store = facts.FileKnowledge(self.store, save, self.repo, self.mapping)
            with self.assertRaises(facts.Unavailable):
                facts.task_snapshot(self.repo, store, False, self.fail)
        resource, = json.loads(published.read_text())["mappings"][0]["resources"]
        self.assertEqual(resource["reference"]["id"], "cg-project-tests")
        report, = resource["document"]["records"]["evidence"]
        self.assertEqual(json.loads(report["content"]["value"])["facts"]["test_roots"],
                         {root: 1 for root in roots})
        self.assertNotIn("never copy this", published.read_text())
        self.assertNotIn("credentials", published.read_text())
        target = self.repo / roots[1] / "nested/test_read.py"
        target.unlink()
        (target.parent / "test_other.py").touch()
        self.commit()
        second, _ = self.publish(count=1)
        self.assertNotEqual(first["source_digest"], second["source_digest"])
        self.store = self.root / "cold"
        self.store.mkdir()
        self.assertEqual(self.publish(count=1)[0], second)
        target.symlink_to(config)
        self.commit()
        self.publish(expected="unknown")
        target.unlink()
        package = self.repo / "pyproject.toml"
        valid = package.read_text()
        for invalid in (valid.replace("tsw_core/src", "other/src"),
                        '[project]\nname="tiny-swarm-world"\n[tool.setuptools]\npackage-dir=1\n'):
            package.write_text(invalid)
            self.commit()
            self.publish(expected="unknown")
        package.write_text(valid)
        config.write_text("[pytest]\ntestpaths = modules/foreign/tests\n")
        self.commit()
        self.publish(expected="unknown")
        toml.write_bytes(original)
        self.commit()
        self.publish()

    def test_reject_option_and_multiple_revision_inputs(self):
        for revision in ("--help", "HEAD\nHEAD"):
            result = subprocess.run(
                [sys.executable, "-B", PUBLISHER, "--repository", self.repo, "--session", "task",
                 "--admission", self.seed, "--revision=" + revision, "--output", self.root / "result"],
                capture_output=True, text=True)
            self.assertEqual(result.returncode, 2)
            self.assertIn("single Git revision", result.stderr)
            self.assertFalse((self.root / "result").exists())

    def test_reject_traversal_and_unsafe_filename(self):
        from local_admission import task_candidate

        for name in ("bad\nname", "../outside"):
            with self.assertRaises((ValueError, PermissionError)), task_candidate(self.store / name):
                self.fail("unsafe destination accepted")
        self.assertFalse((self.root / "outside").exists())

    def test_idle_filter_allowed_but_assigned_filter_never_runs(self):
        self.git("config", "filter.example.clean", "touch ran; cat")
        self.publish()
        self.git("config", "--unset", "filter.example.clean")
        (self.repo / ".gitattributes").write_text("*.toml filter=example\n")
        self.git("add", ".gitattributes")
        self.git("-c", "commit.gpgSign=false", "commit", "-qm", "assign filter")
        self.assertFalse((self.repo / "ran").exists())
        self.git("config", "filter.example.clean", "touch ran; cat")
        self.app.write_text(self.app.read_text() + "# dirty\n")
        self.publish(expected="unknown")
        self.assertFalse((self.repo / "ran").exists())

    def test_repeat_and_restart(self):
        first, path = self.publish()
        self.assertEqual(self.publish(source=path)[0], first)
        self.assertEqual(self.publish("--current")[0], first)
        generation, = self.store.glob("*.json")
        self.assertEqual(hashlib.sha256(generation.read_bytes()).hexdigest(), first["generation"])
        self.assertEqual(json.loads(generation.read_text())["revision"], self.initial)
        generation.write_text("{}")
        self.publish("--current", "unknown")

    def test_branch_rename_delete_and_parallel_worktree(self):
        first, _ = self.publish()
        other = self.root / "other"
        self.git("worktree", "add", "-q", "--detach", other)
        self.bind(other)
        self.publish("--current", "unknown")
        second, _ = self.publish()
        self.assertNotEqual(first["generation"], second["generation"])
        self.bind(self.repo)
        self.git("switch", "-qc", "changed")
        (self.tests / "one.rs").rename(self.tests / "new.rs")
        (self.tests / "two.rs").unlink()
        head = self.commit()
        self.publish("--current", "historical")
        with patch.object(facts, "manifest", side_effect=AssertionError("unchanged manifest")):
            snapshot = facts.reconcile(self.repo, "scope", head, json.loads(
                (self.store / (first["generation"] + ".json")).read_text()))
        self.assertEqual(snapshot["tests"], ["crates/gateway-application/tests/new.rs"])
        changed, path = self.publish()
        self.assertEqual(changed["revision"], head)
        self.assertIn("new.rs", path.read_text())
        self.assertNotIn("one.rs", path.read_text())
        self.git("switch", "-q", "base")
        self.assertEqual(self.publish()[0], first)
        self.bind(other)
        self.assertEqual(self.publish("--current")[0], second)

    def test_dirty_and_kind_change_with_same_names(self):
        prior, _ = self.publish()
        self.app.write_text(self.app.read_text().replace("dev-dependencies", "dependencies"))
        self.publish(expected="dirty")
        self.publish("--current", "dirty")
        self.commit()
        self.publish(expected="unknown")
        self.publish("--current", "historical")
        pointer, = self.store.glob("*.current")
        self.assertEqual(pointer.read_text(), prior["generation"])

    def test_interrupt_after_stage_and_retry(self):
        prior, _ = self.publish()
        (self.tests / "added.rs").touch()
        head = self.commit()
        with locked_store(self.store, writer=True) as publish:
            store = facts.FileKnowledge(self.store, publish, self.repo, self.mapping)

            def interrupt(key):
                self.assertTrue((self.store / (key + ".json")).exists())
                self.publish("--current", "historical")
                raise InterruptedError

            with patch.object(store, "activate", interrupt), self.assertRaises(InterruptedError):
                facts.task_snapshot(self.repo, store, True, facts.canonical)
            self.assertEqual(facts.digest(store.previous()), prior["generation"])
        self.assertEqual(self.publish()[0]["revision"], head)

    def test_change_during_refresh_and_unsafe_output(self):
        prior, _ = self.publish()
        (self.tests / "added.rs").touch()
        self.commit()
        with locked_store(self.store, writer=True) as publish:
            store = facts.FileKnowledge(self.store, publish, self.repo, self.mapping)
            with self.assertRaisesRegex(facts.Unavailable, "dirty"):
                facts.task_snapshot(self.repo, store, True, lambda _: (self.repo / "dirty").touch())
            self.assertEqual(facts.digest(store.previous()), prior["generation"])
        (self.repo / "dirty").unlink()
        output = self.root / str(self.sequence + 1)
        output.symlink_to(self.root / "missing")
        self.publish(expected="unknown")
        self.assertTrue(output.is_symlink())
        self.publish("--current", "historical")

    def test_repository_project_and_input_isolation(self):
        (self.repo / ".env").write_text("never copy this")
        (self.repo / "AGENTS.md").write_text("never copy this")
        (self.tests / "generated_output.rs").touch()
        self.app.write_text(self.app.read_text() + '# never copy this\n')
        self.commit()
        first, candidate = self.publish()
        for path in [candidate, *self.store.iterdir()]:
            self.assertNotIn("never copy this", path.read_text())
            self.assertNotIn("generated_output", path.read_text())
        self.bind(self.repo, "foreign")
        self.publish("--current", "unknown")
        clone = self.root / "clone"
        self.git("clone", "-q", str(self.repo), str(clone))
        self.bind(clone)
        self.publish("--current", "unknown")
        self.assertNotEqual(self.publish()[0]["generation"], first["generation"])

    def test_inherited_alias_and_downstream_tests(self):
        root = self.repo / "Cargo.toml"
        root.write_text(root.read_text() + '[workspace.dependencies]\nshared={package="serde",version="1"}\n')
        self.other.write_text(self.other.read_text() + '[dependencies]\nshared.workspace=true\n')
        self.commit()
        first, _ = self.publish()
        root.write_text(root.read_text().replace("serde", "serde_json"))
        self.commit()
        second, path = self.publish()
        self.assertNotEqual(first["source_digest"], second["source_digest"])
        resources = json.loads(path.read_text())["mappings"][0]["resources"]
        evidence = {r["reference"]["id"]: json.loads(
            r["document"]["records"]["evidence"][0]["content"]["value"])["facts"] for r in resources}
        self.assertEqual(evidence["cg-project-dependencies"]["crates/gateway-cgsl"],
                         [["dependencies", "serde_json"]])
        self.assertEqual(evidence["cg-project-tests"]["affected_members"]["crates/gateway-cgsl"],
                         ["crates/gateway-application", "crates/gateway-cgsl"])

    def test_removed_application_drops_rule(self):
        _, old = self.publish()
        root = self.repo / "Cargo.toml"
        root.write_text(root.read_text().replace('"crates/gateway-application",', ""))
        self.git("rm", "-qr", "crates/gateway-application")
        self.commit()
        _, current = self.publish(source=old, count=3)
        self.assertNotIn("cg-project-cgsl-dev-edge", current.read_text())

    def test_reject_credential_and_oversize_before_activation(self):
        prior, _ = self.publish()
        pointer, = self.store.glob("*.current")
        (self.tests / "new.rs").touch()
        self.commit()
        with locked_store(self.store, writer=True) as publish:
            store = facts.FileKnowledge(self.store, publish, self.repo, self.mapping)
            with self.assertRaises(ValueError):
                store.stage({"data": "x" * 1_048_576})
        token = "ghp_" + "x" * 30
        self.other.write_text(self.other.read_text() + f'[dependencies]\n{token}="1"\n')
        self.commit()
        self.publish(expected="unknown")
        self.assertEqual(pointer.read_text(), prior["generation"])
        for path in self.store.iterdir():
            self.assertNotIn(token, path.read_text())
