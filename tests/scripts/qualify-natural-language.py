#!/usr/bin/env python3
"""Qualify production text ingress on isolated CPU inference and PostgreSQL."""
import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
MODEL = 'qwen3-1.7b-natural-language-v1'


def execute(*command, env=None, capture=False, timeout=900):
    return subprocess.run(command, cwd=ROOT, env=env, check=True, text=True,
                          stdout=subprocess.PIPE if capture else None, timeout=timeout).stdout


def build():
    common = ['--locked', '-p', 'gateway-daemon', '--message-format=json']
    tests = execute('cargo', 'test', *common, '--lib', '--no-run', capture=True)
    bins = execute('cargo', 'build', *common, '--bin', 'cg', '--bin', 'cg-local', '--bin', 'cg-mcp', '--bin', 'cg-prompt',
                   capture=True)
    artifacts = [json.loads(line) for line in (tests + bins).splitlines()]
    for item in artifacts:
        if item['reason'] == 'compiler-message':
            print(item['message']['rendered'], file=sys.stderr)
    fixture, = [item['executable'] for item in artifacts if item.get('executable')
                and item['target']['name'] == 'gateway_daemon' and item['profile']['test']]
    binary, = [item['executable'] for item in artifacts if item.get('executable')
               and item['target']['name'] == 'cg-mcp']
    return {'CG_NL_FIXTURE': fixture, 'CG_QUALIFICATION_BIN_DIR': str(Path(binary).parent)}


def qualify(directory, ordinary=False):
    suite = 'ordinary-candidate-v1' if ordinary else 'natural-language-v1'
    name = 'qwen3-1.7b-ordinary-candidate-v1' if ordinary else MODEL
    revision = execute('git', 'rev-parse', 'HEAD', capture=True).strip()
    dirty = bool(execute('git', 'status', '--porcelain', capture=True))
    print(f'EPIC-10 source {revision} dirty={dirty}', flush=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith(('CG_MODEL_', 'CG_SESSION_'))}
    env.update(build())
    token = directory / 'token'
    token.write_text(secrets.token_hex(32))
    token.chmod(0o600)
    env.update(CG_MODEL_TOKEN_FILE=str(token), CG_MODEL_SERVICE_PORT='0')
    override = directory / 'suite.json'
    override.write_text(json.dumps({'services': {'model-service': {
        'user': f'{os.getuid()}:{os.getgid()}', 'environment': {
        'HOME': '/tmp', 'CG_MODEL_REGISTRY': '/tmp/qualification/registry.json',
        'CG_MODEL_SUITE': f'/models/suites/{suite}.json'}}}}))
    project = 'cg-text-' + secrets.token_hex(8)

    def compose(*args, capture=False):
        return execute('docker', 'compose', '--env-file', '/dev/null', '-p', project,
                       '-f', 'compose.model.yaml', '-f', override, *args, env=env, capture=capture)

    def model(*args):
        return json.loads(compose('exec', '-T', 'model-service', 'python', 'service.py', *args, capture=True))

    try:
        compose('up', '--build', '-d', '--wait', 'model-service')
        address = compose('port', 'model-service', '8091', capture=True).strip()
        if not address.startswith('127.0.0.1:') or model('inspect')['profiles']:
            raise RuntimeError('Expected loopback ingress and an empty model registry')
        env['CG_MODEL_TRUSTED_ORIGIN'] = 'http://' + address
        compose('exec', '-T', 'runtime', 'sh', '-c', 'ollama pull qwen3:1.7b 2>/tmp/model-pull.log || { tail -c 500 /tmp/model-pull.log >&2; exit 1; }')
        profile = model('install', '/models/' + name + '.json')
        evidence = model('test', name)
        if not evidence['passed']:
            raise RuntimeError('Model qualification failed')
        print('Model', name, profile['artifact_digest'], profile['template_digest'],
              'qualification', evidence['binding'], flush=True)
        for sample in evidence['samples']:
            print('Case', sample['case'], 'cold' if sample['cold'] else 'warm',
                  'seconds', round(sample['metrics']['latency_seconds'], 3), flush=True)
        model('promote', name)
        registry = directory / 'registry.json'
        registry.write_text(json.dumps(model('inspect')))
        env['CG_NL_REGISTRY'] = str(registry)
        test = [sys.executable, 'tests/scripts/cognitive-test-host.py', sys.executable,
                'tests/codex-local/qualify_text.py', '-v']
        execute(*test, *(['LiveCandidate'] if ordinary else ['LiveText', 'InstalledText']), env=env)
        compose('stop', 'runtime')
        execute(*test, 'CandidateDown' if ordinary else 'RuntimeDown', env=env)
    finally:
        compose('down', '--volumes', '--rmi', 'local')
    print('Ordinary candidate helper and hook passed with live and stopped runtime.' if ordinary else
          'EPIC-10 live stdio slice passed. Installed Codex included. External connector excluded.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--ordinary', action='store_true', help='Qualify ordinary proposals in an isolated registry')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='cg-text-') as tmp:
        qualify(Path(tmp), args.ordinary)
