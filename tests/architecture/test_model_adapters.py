"""Adapters remain optional outer components and keep live qualification opt-in."""
import importlib.util
import json
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]


class ModelAdaptersArchitecture(unittest.TestCase):
    def test_adapter_dependencies_point_inward(self):
        for layer in ('gateway-domain', 'gateway-application'):
            manifest = (ROOT / 'crates' / layer / 'Cargo.toml').read_text()
            for dependency in ('gateway-daemon', 'reqwest', 'async-openai'):
                self.assertNotIn(dependency, manifest)
        source = (ROOT / 'crates/gateway-daemon/src/model_adapters.rs').read_text()
        for boundary in ('BoundedInvocationPort', 'env_clear()', 'Stdio::null()'):
            self.assertIn(boundary, source)
        execute = source.split('fn execute(', 1)[1].split('fn invoke(', 1)[0]
        self.assertLess(execute.index('check_context(r.context)?'), execute.index('http(self, r.context,'))
        check, http = source.split('fn check_context(', 1)[1].split('fn http(', 1)
        self.assertIn('context.check()', check)
        self.assertLess(http.index('check_context(context)?'), http.index('Command::new('))
        polling = http.split('let status = loop {', 1)[1].split('match child.try_wait()', 1)[0]
        self.assertIn('if let Err(error) = check_context(context)', polling)
        self.assertLess(polling.index('child.kill()'), polling.index('child.wait()'))
        docker = (ROOT / 'services/local-model/Dockerfile').read_text()
        self.assertIn('services/local-model/canonical.py', docker)

    def test_live_profile_contains_only_runtime_credential_reference(self):
        fixture = json.loads((ROOT / 'tests/fixtures/model-adapters-v1/live-profile.example.json').read_text())
        self.assertEqual(fixture['adapters'][1]['credential_env'], 'CG_INDEPENDENT_PROVIDER_KEY')
        source = (ROOT / 'crates/gateway-daemon/tests/model_adapters.rs').read_text()
        self.assertIn('#[ignore = "requires CG_MODEL_ADAPTER_LIVE_PROFILE', source)
        self.assertIn('semantic_qualification', source)

    def test_coverage_gate_is_required_and_rejects_invalid_reports(self):
        gate = next(g for g in json.loads((ROOT / 'tests/scripts/quality-gates.json').read_text())
                    if g['name'].startswith('EPIC-06.09'))
        for requirement in ('--test model_adapters', '--test invocation_host', '--locked', '--fail-under=95', '--self-test'):
            self.assertIn(requirement, gate['command'])
        spec = importlib.util.spec_from_file_location('adapter_coverage', ROOT / 'tests/scripts/check-model-adapters-coverage.py')
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        module.self_test()

    def test_general_coverage_keeps_live_profile_opt_in(self):
        gates = json.loads((ROOT / 'tests/scripts/quality-gates.json').read_text())
        integration_gates = [g for g in gates if '--include-ignored' in g['command']]
        self.assertEqual({g['name'] for g in integration_gates}, {
            'CG-03 registry CLI coverage gate',
            'CG-16 retrieval pipeline coverage gate',
        })
        for gate in integration_gates:
            # The durable recovery fixtures deliberately corrupt their own journals.
            # Keep each coverage epoch separate from the final release evidence.
            self.assertIn('python3 tests/scripts/cognitive-test-host.py -- '
                          'tests/scripts/with-coverage-env.sh cargo llvm-cov', gate['command'])
            self.assertIn('--include-ignored --skip live_adapter_profile', gate['command'])
            self.assertEqual(gate['command'].count('--skip '), 4)
            self.assertIn('--skip natural_language::transport::qualification::registration', gate['command'])
            for case in ('verified_pool_lifecycle', 'runtime_rechecks_schema_and_rejects_migration_login'):
                self.assertIn(f'--skip database::tests::{case}', gate['command'])
        # The registration helper needs the qualification driver's private stdin.
        driver = (ROOT / 'tests/codex-local/qualify_text.py').read_text()
        self.assertIn('natural_language::transport::qualification::registration', driver)
        workflow = (ROOT / '.github/workflows/rust.yml').read_text()
        self.assertIn('database::tests::runtime_rechecks_schema_and_rejects_migration_login -- --ignored --exact', workflow)
        self.assertIn('python3 tests/scripts/test-database-tls.py', workflow)
        tls = (ROOT / 'tests/scripts/test-database-tls.py').read_text()
        self.assertIn('database::tests::verified_pool_lifecycle', tls)
        registry_gate = next(g for g in integration_gates
                             if g['name'] == 'CG-03 registry CLI coverage gate')
        self.assertIn('--fail-under-lines 95', registry_gate['command'])
        self.assertTrue(registry_gate['command'].startswith(
            'CG_TEST_DEVELOPMENT_CLI=1 python3 tests/scripts/cognitive-test-host.py -- '))
        self.assertIn('-p gateway-daemon --all-targets', registry_gate['command'])
