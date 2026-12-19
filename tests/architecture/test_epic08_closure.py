import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


SCRIPTS = Path(__file__).resolve().parents[1] / 'scripts'
SPEC = importlib.util.spec_from_file_location('epic08', SCRIPTS / 'qualify-epic08-closure.py')
GATE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GATE)


class Epic08Closure(unittest.TestCase):
    def test_detects_epic_and_qualification_closures_only(self):
        pr = {'pull_request': {'title': 'Session changes', 'body': 'Refs #271. Closes #278.'}}
        self.assertEqual(GATE.claims(pr), set())
        pr['pull_request']['body'] = 'Closes #271 and https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/279'
        self.assertEqual(GATE.claims(pr), {271, 279})

    def test_closure_claim_without_operator_bundle_fails_the_pr_check(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / 'event.json'
            path.write_text(json.dumps({'pull_request': {'body': 'Closes #279'}}))
            with patch('sys.argv', ['gate', '--revision', 'a' * 40, '--pr-event', str(path)]), \
                    patch('sys.stderr'), self.assertRaises(SystemExit) as exit:
                GATE.main()
            self.assertEqual(exit.exception.code, 1)

    def test_requires_full_live_revision_bound_evidence_and_intact_artifacts(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary).resolve()
            revision = 'a' * 40
            manifest = json.loads((SCRIPTS / 'quality-gates.json').read_text())
            (directory / 'quality.json').write_text(json.dumps({
                'status': 'PASS', 'worktree_status': '', 'revision': revision,
                'gates': [dict(gate, status='PASS', exit_code=0) for gate in manifest],
            }))
            live = {
                'status': 'PASS', 'evidence_kind': 'LIVE', 'level': 'SYSTEM',
                'run_id': 'example-run', 'installed_client': 'test-client',
                'provider_profile': 'test-provider', 'target': 'test-target',
                'operator_approval': 'test-approval', 'receipt': 'operator-receipt.json',
                'client_binary_sha256': 'a' * 64, 'cg_local_sha256': 'b' * 64,
                'cg_mcp_sha256': 'c' * 64, 'provider_profile_sha256': 'd' * 64,
            }
            procedure = {'id': 'example-procedure', 'version': 1, 'digest': 'a' * 64}
            (directory / live['receipt']).write_text(json.dumps({
                **live, 'revision': revision,
                'intake': {'source_revision': 'issue-v1', 'authenticated': True, 'clarification_revalidated': True},
                'effect': {'dispatch': 'mutate-1', 'provider_change': 'change-1', 'consent': 'receipt-1',
                           'readback_request': 'read-1', 'readback_change': 'change-1', 'verified_goal': True},
                'reuse': {'followup_run': 'run-2', 'verified_experience': 'experience-1', 'approval': 'approval-1',
                          'procedure': procedure, 'executed_procedure': procedure},
            }))
            report = {
                'schema_version': 1, 'issue': 271, 'revision': revision,
                'source_dirty': False, 'release_status': 'COMPLETE', 'quality_summary': 'quality.json',
                'live_system': live,
                'criteria': {key: {'status': 'PASS', 'artifacts': ['operator-receipt.json']}
                             for key in GATE.REQUIRED},
                'artifact_sha256': {part.name: hashlib.sha256(part.read_bytes()).hexdigest()
                                    for part in directory.iterdir()},
            }
            GATE.validate(report, revision, directory)
            with self.assertRaisesRegex(ValueError, 'revision differs'):
                GATE.validate(report, 'b' * 40, directory)
            report['live_system']['evidence_kind'] = 'SYNTHETIC'
            with self.assertRaisesRegex(ValueError, 'live system qualification'):
                GATE.validate(report, revision, directory)
            report['live_system']['evidence_kind'] = 'LIVE'
            report['criteria']['279-11']['status'] = 'NOT_RUN'
            with self.assertRaisesRegex(ValueError, '279-11'):
                GATE.validate(report, revision, directory)
            report['criteria']['279-11']['status'] = 'PASS'
            (directory / 'operator-receipt.json').write_text('{"changed":true}')
            with self.assertRaisesRegex(ValueError, 'digest mismatch'):
                GATE.validate(report, revision, directory)
