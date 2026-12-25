"""Regression for the dependency-kind decision from the #477 Codex pilot."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

PUBLISHER = Path(__file__).resolve().parents[2] / "scripts/publish-local-project-facts.py"


@unittest.skipUnless(sys.platform == "linux", "Private admissions require Linux")
class ProjectFactsTests(unittest.TestCase):
    def test_dependency_kind_change_rejects_dev_only_refresh(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            repo = root / "repo"
            app = repo / "crates/gateway-application/Cargo.toml"
            app.parent.mkdir(parents=True)
            (repo / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["crates/gateway-application", "crates/gateway-cgsl"]\n'
            )

            def git(*args):
                return subprocess.check_output(["git", "-C", repo, *args], text=True).strip()

            def commit_edge(kind):
                app.write_text(f'[{kind}]\ngateway-cgsl = {{ path = "../gateway-cgsl" }}\n')
                git("add", "Cargo.toml", "crates/gateway-application/Cargo.toml")
                git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                    "-c", "commit.gpgSign=false", "commit", "-qm", kind)
                return git("rev-parse", "HEAD")

            def publish(revision, source, output):
                return subprocess.run(
                    [sys.executable, "-B", PUBLISHER, "--repository", repo, "--revision", revision,
                     "--session", "pilot", "--admission", source, "--output", output],
                    capture_output=True, text=True,
                )

            git("init", "-q")
            initial = root / "initial.json"
            initial.touch(mode=0o600)
            initial.write_text(json.dumps({"schema_version": 1, "mappings": [{
                "repository": str(repo), "session_id": "pilot", "resources": [],
                "scope": {"workspace_id": "w", "project_id": "p", "binding_id": "b"},
            }]}))

            previous = root / "previous.json"
            dev = commit_edge("dev-dependencies")
            result = publish(dev, initial, previous)
            self.assertEqual(result.returncode, 0, result.stderr)
            saved = previous.read_bytes()
            resources = json.loads(saved)["mappings"][0]["resources"]
            edge, = [r for r in resources if r["reference"]["id"] == "cg-project-cgsl-dev-edge"]
            self.assertEqual(edge["reference"]["revision"], dev)
            entry, = edge["document"]["observed_state"]["entries"]
            self.assertEqual(entry["subject"], "architecture.application_cgsl_dev_only")
            self.assertIs(entry["value"]["value"], True)

            normal = commit_edge("dependencies")
            candidate = root / "candidate.json"
            result = publish(normal, previous, candidate)
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertIn(f"at {normal} does not match the dev-only claim", result.stderr)
            self.assertFalse(candidate.exists())
            self.assertEqual(previous.read_bytes(), saved)
