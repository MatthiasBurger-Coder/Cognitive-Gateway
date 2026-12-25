"""Real cg-verify CLI and PostgreSQL, invoked by the daemon integration suite."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import uuid


@unittest.skipUnless(os.environ.get("CG_TEST_VERIFIER") and
                     os.environ.get("CG_COGNITIVE_TEST_DATABASE"), "requires quality host")
class Verifier(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.admission = self.root / "admission.json"
        binding = "verify-" + uuid.uuid4().hex
        mapping = dict(repository=str(self.root), principal="operator", session_id="test-session",
                       canonical_scope=binding, revision="mapping-test", resources=[],
                       scope=dict(workspace_id="test", project_id="main", binding_id=binding))
        self.admission.write_text(json.dumps(dict(schema_version=1, mappings=[mapping])))
        self.env = {key: os.environ[key] for key in
                    ("PATH", "HOME", "CG_POSTGRES_ENV_FILE", "LLVM_PROFILE_FILE")
                    if key in os.environ}
        self.assertIn("CG_POSTGRES_ENV_FILE", self.env)

    def invoke(self, action, *args, status=0):
        result = subprocess.run([os.environ["CG_TEST_VERIFIER"], action, self.admission, *args],
                                cwd=self.root, env=self.env, text=True, capture_output=True,
                                timeout=45)
        self.assertEqual(result.returncode, status, result.stderr)
        if status == 2:
            self.assertIn("CG verification unavailable", result.stderr)
            return
        return [json.loads(line) for line in result.stdout.splitlines()]

    def test_selection_rechecks_evidence_and_recovers_from_failure(self):
        target = ["python:demo", "test_sample"]
        path = "tests/demo/test_sample.py"
        suite = self.root / path
        suite.parent.mkdir(parents=True)
        fixture = ("import unittest\nclass Sample(unittest.TestCase):\n"
                   "    def test_value(self):\n        self.assertTrue(False)\n")
        suite.write_text(fixture)
        plan, = self.invoke("plan", *target)
        self.assertEqual(plan["history"]["failures"], 0)
        _, failed = self.invoke("run", *target, "--for", "admission.json", status=1)
        self.assertEqual(failed["result"]["failed"], 1)
        declared, = self.invoke("related", "admission.json")
        self.assertEqual(declared["related"][0]["relation"], "declared")
        self.invoke("run", *target, "--observed", "admission.json", failed["memory"], status=2)
        related, = self.invoke("related", path)
        self.assertEqual(related["related"], [dict(target=target, relation="executed",
                                                   source=failed["memory"])])
        self.invoke("run", *target, "--observed", path, "foreign", status=2)
        suite.write_text(fixture.replace("False", "True"))
        plan, passed = self.invoke("run", *target, "--observed", path, failed["memory"])
        self.assertEqual(plan["history"]["regression"], "test_sample.sample.test_value")
        self.assertTrue(passed["result"]["passed"])
        self.assertNotEqual(passed["memory"], failed["memory"])
        plan, = self.invoke("plan", *target)
        self.assertEqual((plan["history"]["successes"], plan["history"]["failures"]), (1, 1))
        self.invoke("related", "../outside", status=2)
        self.invoke("plan", "python:demo", "bad-suite", status=2)

    def test_cargo_integration_target(self):
        suite = self.root / "crates/demo/tests/sample.rs"
        suite.parent.mkdir(parents=True)
        suite.write_text("#[test] fn sample() {}\n")
        (self.root / "Cargo.toml").write_text(
            '[package]\nname="demo"\nversion="0.1.0"\nedition="2021"\n'
            '[[test]]\nname="sample"\npath="crates/demo/tests/sample.rs"\n')
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root,
                       env=self.env, check=True, timeout=30)
        plan, passed = self.invoke("run", "demo", "sample")
        self.assertEqual(plan["target"], ["demo", "sample"])
        self.assertEqual(passed["result"]["tests"], 1)
        self.assertTrue(passed["result"]["passed"])


if __name__ == "__main__":
    unittest.main()
