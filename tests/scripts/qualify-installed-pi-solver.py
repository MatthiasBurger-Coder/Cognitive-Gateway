"""Run a synthetic context task through an installed offline Pi extension."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tests/codex-local'))
from test_sessions import SharedSessions, VALIDATORS, existing


class PiFixture(SharedSessions):
    def setup_project(self, name):
        repo = self.root / name
        repo.mkdir()
        setup = self.root / ('setup-' + name)
        subprocess.run([existing.BIN / 'cg-local', '--setup', '--repository', repo,
                        '--output', setup, '--bin-dir', existing.BIN, '--client-name', 'pi',
                        '--client-version', self.version], check=True, capture_output=True, timeout=15)
        return tuple(json.loads((setup / file).read_text()) for file in ('launch.json', 'request.json'))


def run(pi, home):
    env = dict(HOME=str(home), PATH='/usr/bin:/bin', PI_OFFLINE='1')
    version = subprocess.check_output([pi, '--version'], text=True, cwd=home, env=env, timeout=15).strip()
    fixture = PiFixture()
    fixture.version = version
    try:
        fixture.setUp()
        fixture.configure()
        fixture.activate_solver_fixture()
        fixture.config['artifact_solver_origin'] = 'pi'
        fixture.save()
        started = fixture.start()
        selection = dict(schema='solver-selection/v1', mode='auto', preview=True)
        requests = [fixture.mutate('continue', started, name, solver_selection=choice) for name, choice in (
            ('pi-preview', selection),
            ('pi-pin', dict(selection, mode='manual', candidate_id='local', preview=False)),
            ('pi-run', dict(selection, preview=False)))]
        expected = fixture.cli(requests[0])
        for index, request in enumerate(requests):
            (home / f'{index}.json').write_text(json.dumps(request))
        config = {'binary': str((existing.BIN / 'cg-local').resolve()), 'launch': fixture.launch}
        env['CG_PI_TEST_LAUNCH'] = json.dumps(config)
        extension = Path(__file__).with_name('pi-solver-fixture.ts')
        subprocess.run([pi, '--mode', 'rpc', '--no-session', '--no-tools', '--no-extensions',
                        '--no-skills', '--no-prompt-templates', '--no-themes', '--no-context-files',
                        '--extension', extension], input=b'', capture_output=True, cwd=home,
                       env=env, timeout=60, check=True)
        results = json.loads((home / 'results.json').read_text())
        for result in results:
            VALIDATORS['response'].validate(result)
        preview, denied, done = results
        fixture.assertEqual(preview, expected)
        fixture.assertEqual(preview['result']['session'], started['result']['session'])
        fixture.assertEqual(preview['result']['budget'], started['result']['budget'])
        fixture.assertEqual(preview['result']['solver']['attempts'], [])
        fixture.assertEqual(preview['result']['solver']['selected'], 'context-artifact')
        fixture.assertEqual(denied['diagnostics'], [{'code': 'CG_SOLVER_PIN_CONFLICT'}])
        fixture.assertEqual(done['result']['solver']['attempts'], [
            {'ordinal': 1, 'candidate': 'context-artifact', 'observed': None, 'outcome': 'SUCCESS'}])
        fixture.assertEqual(done['result']['budget']['actions'], 1)
        inspected = fixture.cli(fixture.inspect(done))
        fixture.assertEqual(inspected['result']['session'], done['result']['session'])
        fixture.assertEqual(inspected['result']['session']['state'], 'completed')
        session = inspected['result']['session']
        fixture.assertTrue(session['final_evidence'])
        readback = fixture.cli({'uri': fixture.result_uri(session)}, 'session.result')['result']
        fixture.assertEqual(readback['outcome'], 'verified')
        fixture.assertEqual(readback['final_evidence'], session['final_evidence'])
        print(json.dumps({'client': 'pi', 'version': version, 'transport': 'cg-local',
                          'pin': denied['diagnostics'][0]['code'], 'attempts': 1, 'outcome': readback['outcome']}))
    finally:
        fixture.doCleanups()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--pi', required=True, type=Path, help='Direct installed Pi executable')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temporary:
        run(args.pi.resolve(strict=True), Path(temporary))
