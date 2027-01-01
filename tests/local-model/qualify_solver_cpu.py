#!/usr/bin/env python3
"""Offline Linux integration test for the CPU coding service, using synthetic data only."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import threading
import time
import urllib.request

MANIFEST = Path('manifests/registry.ollama.ai/library/qwen3/1.7b')
MODEL = 'qwen3-1.7b-coding-solver-v1'


def digest(data):
    return hashlib.sha256(data).hexdigest()


def require(value, message):
    if not value:
        raise RuntimeError(message)


def inputs(directory, expected):
    manifest = directory / MANIFEST
    raw = manifest.read_bytes()
    require(digest(raw) == expected, 'unapproved source manifest')
    data = json.loads(raw)
    for layer in [data['config'], *data['layers']]:
        pin = layer['digest']
        require(re.fullmatch(r'sha256:[a-f0-9]{64}', pin), 'invalid layer')
        path = directory / 'blobs' / pin.replace(':', '-')
        require(path.is_file() and not path.is_symlink(), 'missing layer')
        yield path, pin[7:]


def isolated_command(args):
    repo = Path(__file__).resolve().parents[2]
    models = args.models.resolve(strict=True)
    command = [
        '/usr/bin/bwrap', '--unshare-all', '--die-with-parent', '--clearenv',
        '--ro-bind', '/usr', '/usr', '--symlink', 'usr/bin', '/bin',
        '--symlink', 'usr/lib', '/lib', '--symlink', 'usr/lib64', '/lib64',
        '--dev', '/dev', '--proc', '/proc', '--tmpfs', '/tmp', '--chdir', '/tmp',
    ]
    mounts = [
        (Path(__file__), '/opt/test.py'),
        (repo / 'target/debug/cg-solver-profile', '/opt/cg-solver-profile'),
        (repo / 'services/local-model', '/opt/cg/local-model'),
        (repo / 'schemas/model-profile.schema.json', '/opt/schemas/model-profile.schema.json'),
        (repo / f'models/{MODEL}.json', f'/opt/models/{MODEL}.json'),
        (repo / 'models/suites/coding-intent-v1.json', '/opt/suite.json'),
        (args.ollama_home, '/opt/ollama'),
        (models / MANIFEST, f'/models/{MANIFEST}'),
    ]
    for path, _ in inputs(models, args.manifest_sha256):
        mounts.append((path, f'/models/blobs/{path.name}'))
    for src, dst in mounts:
        command.extend(['--ro-bind', str(src.resolve(strict=True)), dst])
    for key, value in {
        'HOME': '/tmp', 'PATH': '/usr/bin:/bin', 'OLLAMA_NO_CLOUD': '1',
        'OLLAMA_MODELS': '/models', 'CG_MODEL_SUITE': '/opt/suite.json',
        'CG_MODEL_ROUTES': 'invoke', 'CG_MODEL_TIMEOUT': '120',
        'CG_MODEL_TOKEN_FILE': '/tmp/token',
    }.items():
        command.extend(['--setenv', key, value])
    return command + ['/usr/bin/python3', '-IB', '/opt/test.py', args.manifest_sha256]


def exercise_patch(origin, token, profile):
    def obj(**fields):
        return dict(type='object', additionalProperties=False, required=list(fields), properties=fields)

    def fixed(value):
        return dict(type='string', enum=[value])

    # The host supplies the exact acceptance hashes. Only the replacement text is free.
    old = 'def add(a, b): return a - b'
    expected = old.replace(' - ', ' + ')
    metadata = dict(path='math.py', before=digest(old.encode()), after=digest(expected.encode()))
    edit = obj(**{key: fixed(value) for key, value in metadata.items()}, content=dict(type='string'))
    binding = digest(b'fixture')
    schema = obj(schema=fixed('patch/v1'), binding=fixed(binding), base=fixed('a' * 40),
                 edits=dict(type='array', minItems=1, maxItems=1, items=edit))
    prompt = ('In the edits array set content to the corrected source code for the file math.py. '
              'Keep all characters including spaces exactly as in the original except replace '
              'subtraction with addition. No markdown or newline. The original source is: ' + old)
    body = dict(schema_version='1.0', model_id=MODEL, model_version=profile['model_version'],
                artifact_digest=profile['artifact_digest'], input_contract='prompt-ir-v1',
                output_contract='patch-v1', messages=[
                    dict(role='system', content='Output the JSON patch only.'),
                    dict(role='user', content=prompt)],
                max_output_tokens=512, context_limit=2048, options={'temperature': 0},
                structured_output_mode='JSON_SCHEMA', output_schema=schema)
    req = urllib.request.Request(origin + '/v1/invoke', data=json.dumps(body).encode(),
                                 headers={'Authorization': 'Bearer ' + token, 'Content-Type': 'application/json'})
    with urllib.request.urlopen(req, timeout=125) as response:
        reply = json.load(response)
    require(reply['artifact_digest'] == profile['artifact_digest'], 'reply artifact drift')
    require(json.loads(reply['content']) == dict(schema='patch/v1', binding=binding,
            base='a' * 40, edits=[dict(**metadata, content=expected)]), 'unexpected synthetic edit')
    return reply['usage']


def exercise_service(expected):
    sys.path.insert(0, '/opt/cg/local-model')
    import ingress
    import service

    token = secrets.token_hex(32)
    Path('/tmp/token').write_text(token)
    profile = service.load(Path(f'/opt/models/{MODEL}.json'))
    registry = service.Registry()
    for _ in range(60):
        try:
            registry.runtime.call('/api/version')
            break
        except service.ModelError:
            time.sleep(0.2)
    identity = registry.runtime.identity(profile)
    require(identity['artifact_digest'] == 'sha256:' + expected, 'snapshot drift')
    require(profile['runtime_version'] == identity['runtime_version'], 'runtime drift')
    require(profile['quantization'] == identity['quantization'], 'quantization drift')
    require(profile['qualification_status'] == 'unqualified' and profile['lifecycle'] == 'candidate',
            'expected a fresh candidate')
    profile.update(identity)
    profile['provenance']['revision'] = identity['artifact_digest']
    service.validate(service.load(service.SCHEMA), profile)
    with registry.locked(operation=True):
        # The mount pins the existing tag. Do not pull or create a model on the operator host.
        require(not registry.state['profiles'], 'expected disposable registry')
        registry.state['profiles'][MODEL] = {'profile': profile, 'evidence': None}
        registry.save('offline-fixture', MODEL)
        evidence = registry.qualify(MODEL)
        require(evidence['passed'], 'reference qualification failed')
        registry.promote(MODEL)
    with ingress.Server(('127.0.0.1', 0), service.Handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        origin = f'http://127.0.0.1:{server.server_port}'
        os.environ['CG_MODEL_TRUSTED_ORIGIN'] = origin
        try:
            wrong = ('1' if expected[0] == '0' else '0') + expected[1:]
            for pin, success in [(wrong, False), (expected, True)]:
                result = subprocess.run(['/opt/cg-solver-profile', 'probe-qwen',
                                         str(server.server_port), MODEL, pin],
                                        capture_output=True, timeout=14)
                require(result.returncode == (0 if success else 2), 'unexpected probe status')
            usage = exercise_patch(origin, token, profile)
        finally:
            server.shutdown()
            thread.join()
    print(json.dumps(dict(manifest=expected, samples=len(evidence['samples']),
                          wrong_pin_rejected=True, synthetic_patch=True, usage=usage)))


def main():
    if Path(__file__).resolve() == Path('/opt/test.py') and len(sys.argv) == 2:
        os.umask(0o077)
        devices = Path('/proc/net/dev').read_text().splitlines()[2:]
        require([line.partition(':')[0].strip() for line in devices] == ['lo'], 'network not isolated')
        for path, pin in inputs(Path('/models'), sys.argv[1]):
            with path.open('rb') as stream:
                require(hashlib.file_digest(stream, 'sha256').hexdigest() == pin, 'layer drift')
        server = subprocess.Popen(['/opt/ollama/bin/ollama', 'serve'], stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL)
        try:
            exercise_service(sys.argv[1])
        finally:
            server.terminate()
            server.wait(timeout=10)
        return
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--models', required=True, type=Path)
    parser.add_argument('--ollama-home', required=True, type=Path)
    parser.add_argument('--manifest-sha256', required=True)
    args = parser.parse_args()
    subprocess.run(isolated_command(args), check=True, timeout=1800)


if __name__ == '__main__':
    main()
