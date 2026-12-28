"""Exercise the private feedback command in a disposable PostgreSQL cluster."""
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
Host = runpy.run_path(str(Path(__file__).with_name("cognitive-test-host.py")))["CognitiveTestHost"]


def private(path, data):
    path.write_text(data if isinstance(data, str) else json.dumps(data))
    path.chmod(0o600)


def key(path):
    subprocess.run(["openssl", "genpkey", "-algorithm", "ED25519", "-out", path], check=True)
    der = subprocess.check_output(["openssl", "pkey", "-in", path, "-pubout", "-outform", "DER"])
    return list(der[-32:])


@unittest.skipUnless(os.environ.get("CG_FEEDBACK_BIN"), "build cg-feedback")
class Feedback(unittest.TestCase):
    def setUp(self):
        self.binary = Path(os.environ["CG_FEEDBACK_BIN"]).resolve()
        self.host = self.enterContext(Host())
        self.base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.work = self.base / "workspace"
        self.work.mkdir()
        self.user, self.reviewer = self.base / "user", self.base / "reviewer"
        self.admission = self.base / "admission"
        self.store = self.base / "store"
        private(self.store, self.host.environment["CG_COGNITIVE_TEST_DATABASE"])
        self.policy = dict(policy="a"*64, reviewer="curator", public_key=key(self.reviewer),
                           feedback=dict(user_key=key(self.user), styles=["concise", "detailed"], corrections=True))
        self.config = json.loads((ROOT / "examples/codex-local/admission.example.json").read_text())
        self.mapping = self.config["mappings"][0]
        self.mapping.update(repository=str(self.work), sessions=dict(
            store_file=str(self.store), intent=json.loads((ROOT / "tests/fixtures/declarative-cli/intent.json").read_text()),
            execution=dict(mode="DEVELOPMENT", profile="FULL_PATH"), max_actions=3, max_retries=1,
            ttl_ms=60000, enabled=True, consent_required=True, issuers=["operator"], experience_review=self.policy))

    def call(self, operation, *, deny=False, cwd=None, **data):
        private(self.admission, self.config)
        request = self.base / "request"
        private(request, dict(operation=operation, **data))
        reply = subprocess.run([self.binary, self.admission, request], cwd=cwd or self.work,
                               capture_output=True, text=True, timeout=15)
        self.assertEqual(reply.returncode, 2 if deny else 0, reply.stderr)
        if deny:
            self.assertEqual(reply.stdout, "")
            self.assertTrue(reply.stderr.startswith("CG_"))
            return
        return json.loads(reply.stdout)

    def signed(self, statement, signer):
        target = self.base / "signed"
        private(target, json.dumps(statement, sort_keys=True, separators=(",", ":"), ensure_ascii=False))
        sig = subprocess.check_output(["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", signer, "-in", target])
        return dict(statement=statement, signature=list(sig))

    def status(self):
        scope = self.mapping["scope"]
        owner = dict(principal="operator", workspace=scope["workspace_id"], project=scope["project_id"],
                     binding=scope["binding_id"], client_owner=self.mapping["session_id"])
        task = dict(owner=owner, scope=self.mapping["canonical_scope"], session="task", run="run-task",
                    revision=2, policy=self.policy["policy"], reader_account=7, verifier_app=15368,
                    check_suite=99, repository=11, issue=583, pull=12, base="1"*40, head="2"*40, tree="3"*40,
                    merge="6"*40, paths=["file"], workflow=14, workflow_path=".github/workflows/test.yml",
                    workflow_blob="4"*40, ci_run=15, attempt=2, jobs=["test", "architecture", "ci"])
        profile = self.base / "status"
        private(profile, dict(assignment=task, database=self.store.read_text(), account=7, verifier_app=15368,
                              token="fixture", git="/unused", curl="/unused", workspace=str(self.work), checkout="/other"))
        raw = subprocess.check_output([self.binary.with_name("cg-verify-development"), "--status", profile, "10"])
        self.assertNotIn(b"review_style", raw)
        self.assertNotIn(b"advice_digest", raw)
        return json.loads(raw)["feedback"]

    def counts(self):
        sql = """SELECT (SELECT COUNT(*) FROM cg_cognitive_journals WHERE kind LIKE 'feedback-v1-%'),
                        (SELECT COUNT(*) FROM cg_cognitive_journals WHERE kind LIKE 'development-v1-%'),
                        (SELECT COUNT(*) FROM cg_memory_entries),(SELECT COUNT(*) FROM cg_verified_executions)"""
        return subprocess.check_output(["docker", "exec", self.host.name, "psql", "-XqAt", "-U",
                                        "cognitive_gateway", "-d", "cognitive_gateway", "-c", sql], text=True).strip()

    def test_preview_amend_replay_and_withdraw(self):
        preference = dict(purpose="preference", style="concise")
        self.call("preview", proposal=preference, imported="confirm", deny=True)
        self.call("preview", proposal=dict(preference, style='"approve"'), deny=True)
        preview = self.call("preview", proposal=preference)
        self.assertEqual(preview["retention_seconds"], 2592000)
        self.assertEqual(preview["authority"]["scope"], self.mapping["canonical_scope"])
        self.assertEqual(self.counts(), "0|0|0|0")
        consent = self.signed(preview, self.user)
        self.call("apply", **self.signed(preview, self.reviewer), deny=True)
        self.call("apply", **dict(consent, statement=dict(preview, purpose="correction")), deny=True)
        self.assertEqual(self.counts(), "0|0|0|0")
        saved = self.call("apply", **consent)
        self.assertEqual(self.call("apply", **consent), saved)
        self.assertEqual(self.status(), dict(confirmed=1, pending_review=0))
        self.assertEqual(self.counts(), "1|0|0|0")
        def later():
            return self.call("use", purpose="preference", task="later")["advice"]
        self.assertEqual(later(), dict(review_style="concise"))
        self.call("use", purpose="preference", task="later", cwd=self.base, deny=True)
        self.mapping["principal"] = "other"
        self.mapping["sessions"]["issuers"] = ["other"]
        self.assertIsNone(later())
        self.mapping["principal"] = "operator"
        self.mapping["sessions"]["issuers"] = ["operator"]
        amendment = self.call("preview", proposal=dict(preference, style="detailed"))
        self.call("apply", **self.signed(amendment, self.user))
        self.assertEqual(later(), dict(review_style="detailed"))
        self.policy["feedback"]["styles"] = ["concise"]
        self.assertIsNone(later())
        view = self.call("inspect", purpose="preference")
        withdrawal = self.signed(view["withdraw"], self.user)
        self.call("apply", **withdrawal)
        self.assertEqual(self.status(), dict(confirmed=0, pending_review=0))
        self.policy["feedback"]["styles"].append("detailed")
        self.call("apply", **consent, deny=True)
        self.assertIsNone(later())
        self.assertEqual(self.counts(), "1|0|0|0")

    def test_reproducible_correction_requires_independent_review(self):
        example = dict(purpose="correction", advice_digest="b"*64, expires_at=100, recommended_at=100)
        self.call("preview", proposal=dict(example, recommended_at=99), deny=True)
        for action in ["reject", "approve"]:
            proposal = self.call("preview", proposal=example)
            self.call("apply", **self.signed(proposal, self.user))
            self.assertIsNone(self.call("use", task="later", purpose="correction")["advice"])
            view = self.call("inspect", purpose="correction")
            self.assertEqual(self.status(), dict(confirmed=1, pending_review=1))
            self.call("apply", **self.signed(view[action], self.user), deny=True)
            self.call("apply", **self.signed(view[action], self.reviewer))
            advice = self.call("use", task="later", purpose="correction")["advice"]
            self.assertEqual(advice, None if action == "reject" else dict(check_expiry_before_reuse=True))
        self.assertEqual(self.counts(), "1|0|0|0")
        self.policy["public_key"] = self.policy["feedback"]["user_key"]
        self.call("use", task="later", purpose="correction", deny=True)


if __name__ == "__main__":
    if os.environ.get("CG_TEST_DEVELOPMENT_CLI") == "1":
        result = unittest.main(exit=False).result
        if result.testsRun < 2 or result.skipped or not result.wasSuccessful():
            raise SystemExit("Both feedback workflows must run and pass")
    else:
        unittest.main()
