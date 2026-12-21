"""K2 live cancellation check, run only by qualify-ollama-cancellation.sh."""
import http.client
import json
import os
from pathlib import Path
import secrets
import tempfile
import threading
import time

# Registry, suite, qualification evidence and client identity are all fixtures.
# They are confined to the test container's tmpfs. Never install or promote.
root = Path(tempfile.mkdtemp())
state = root / 'fixture.json'
secret = root / 'token'
secret.write_text(secrets.token_hex(32))
secret.chmod(0o600)
os.environ.update(CG_MODEL_REGISTRY=str(state), CG_MODEL_TOKEN_FILE=str(secret),
                  CG_MODEL_SUITE=str(root / 'suite.json'), CG_MODEL_TIMEOUT='60')
import service
import ingress


def wait(fn, seconds=5):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        value = fn()
        if value:
            return value
        time.sleep(.005)
    raise RuntimeError('missing K2 observation')


def event(index, kind):
    lines = Path('/events').read_text().split('\n')[:-1]
    if len(lines) <= index:
        return None
    name, *values = lines[index].split()
    assert name == kind, (index, name)
    clock, pid, slot, seq, limit, count, reason = map(int, values)
    assert slot == 0 and seq == index // 3 + 1 and limit == 256
    return clock, pid, count, reason


def configure(short=False):
    registry = service.Registry()
    profile = service.load('/models/qwen3-1.7b-canonical-v1.json')
    profile.update(registry.runtime.identity(profile), lifecycle='active', qualification_status='passed',
                   context_limit=2048)
    assert profile['runtime_version'] == '0.11.10'
    assert profile['artifact_digest'] == 'sha256:8f68893c685c3ddff2aa3fffce2aa60a30bb2da65ca488b61fff134a4d1730e7'
    suite = service.load('/models/suites/semantic-proposal-v1.json')
    suite['system'] = 'Return the required JSON.'
    suite['output_schema'] = {'type': 'object', 'properties': {'code': {'enum': ['1234567890' * 90]}},
                              'required': ['code'], 'additionalProperties': False}
    if short:
        suite['output_schema'] = {'type': 'object', 'properties': {'code': {'enum': ['ok']}},
                                  'required': ['code'], 'additionalProperties': False}
    service.SUITE.write_text(json.dumps(suite))
    with registry.locked():
        registry.state['aliases'][profile['role']] = profile['model_id']
        registry.state['profiles'][profile['model_id']] = {
            'profile': profile, 'evidence': {'passed': True, 'binding': registry.binding(profile, suite)}}
        registry.save('fixture', profile['model_id'])
    common = dict(schema_version='1.0', input_contract=suite['input_contract'],
                  output_contract=suite['output_contract'], output_schema=suite['output_schema'])
    return {
        'infer': dict(common, role=profile['role'], prompt='Return the code.'),
        'invoke': dict(common, model_id=profile['model_id'], model_version=profile['model_version'],
                       artifact_digest=profile['artifact_digest'], max_output_tokens=256,
                       structured_output_mode='JSON_SCHEMA', context_limit=2048,
                       options={'temperature': 0, 'seed': 0},
                       messages=[{'role': 'system', 'content': suite['system']},
                                 {'role': 'user', 'content': 'Return the code.'}])}


def send(server, route, body):
    client = http.client.HTTPConnection(*server.server_address, timeout=70)
    client.request('POST', '/v1/' + route, json.dumps(body),
                   {'Authorization': 'Bearer ' + secret.read_text()})
    return client


def live_mutation(pid, index):
    # A completable but nontrivial constrained output leaves time for
    # administrative operations. Check the first token before changing state.
    body = configure()['invoke']
    body['output_schema']['properties']['code']['enum'] = ['1234567890' * 24]
    with service.Registry().locked() as r:
        replacement = dict(r.profile(body['model_id']), model_id='replacement', lifecycle='candidate')
        r.state['profiles']['replacement'] = {
            'profile': replacement,
            'evidence': {'passed': True, 'binding': r.binding(replacement, service.load(service.SUITE))}}
        r.save('fixture', 'replacement')
    os.environ['CG_MODEL_ROLE'] = replacement['role']
    with ingress.Server(('127.0.0.1', 0), service.Handler) as server:
        thread = threading.Thread(target=server.serve_forever, args=(.02,), daemon=True)
        thread.start()
        try:
            client = send(server, 'invoke', body)
            first, current, _, _ = wait(lambda: event(index + 1, 'first'))
            assert current == pid
            ready = http.client.HTTPConnection(*server.server_address, timeout=3)
            ready.request('GET', '/ready')
            assert ready.getresponse().status == 200
            ready.close()
            with service.Registry().locked(operation=True) as r:
                r.promote('replacement')
                r.rollback(replacement['role'])
                r.disable('replacement')
                assert r.state['aliases'][replacement['role']] == body['model_id']
            changed = time.monotonic_ns()
            response = client.getresponse()
            assert response.status == 503 and json.load(response)['error'] == 'registry_changed'
            client.close()
            end, current, count, reason = wait(lambda: event(index + 2, 'release'))
            assert current == pid and reason == 0 and first < changed < end
            print('K3 PASS ready=200 promote rollback disable stale=503 pid', pid,
                  'first_ns', first, 'changed_ns', changed, 'end_ns', end, 'tokens', count)
        finally:
            server.shutdown()
            thread.join()


def run():
    requests = configure()
    pid = None
    index = 0
    for route, body in requests.items():
        for mode in ('control', 'disconnect', 'deadline'):
            with ingress.Server(('127.0.0.1', 0), service.Handler) as server:
                thread = threading.Thread(target=server.serve_forever, args=(.02,), daemon=True)
                thread.start()
                try:
                    if mode == 'deadline':
                        server.timeout_seconds = 2
                    begin = time.monotonic_ns()
                    client = send(server, route, body)
                    first, current, _, _ = wait(lambda: event(index + 1, 'first'), 60)
                    pid = pid or current
                    assert pid == current and first > begin
                    if mode == 'control':
                        # The grammar forces length exhaustion. A truncated
                        # proposal must never be accepted as a successful result.
                        assert client.getresponse().status == 503
                        trigger = 0
                    elif mode == 'disconnect':
                        time.sleep(.5)
                        trigger = time.monotonic_ns()
                        client.close()
                    else:
                        trigger = begin + 2_000_000_000
                        assert client.getresponse().status == 504
                    client.close()
                    end, current, tokens, reason = wait(lambda: event(index + 2, 'release'))
                    print(route, mode, 'pid', current, 'seq', index // 3 + 1, 'first_ns', first,
                          'trigger_ns', trigger, 'end_ns', end, 'tokens', tokens, 'reason', reason)
                    assert pid == current
                    if mode == 'control':
                        control = end - first
                        assert reason == 1 and tokens == 256 and control > 7_000_000_000
                    else:
                        assert reason == 2 and 0 < tokens < 256 and first < trigger <= end
                        assert trigger - first + 5_000_000_000 < control and end - trigger <= 5_000_000_000
                        wait(lambda: server.capacity.quarantined == 1)
                        retry = send(server, route, body)
                        assert json.loads(retry.getresponse().read())['error'] == 'runtime_quarantined'
                        retry.close()
                        assert ingress.Capacity().quarantined == 1
                        # The test supervisor has observed the exact release.
                        # Clear only this isolated fixture's marker after proof.
                        marker, = ingress.marker_dir().glob('job-*')
                        marker.unlink()
                        server.capacity = ingress.Capacity()
                        server.timeout_seconds = 15
                        recovery = send(server, route, configure(short=True)[route])
                        response = recovery.getresponse()
                        assert response.status == 200 and json.load(response)['kind'] == 'proposal'
                        recovery.close()
                        finished, recovery_pid, count, reason = wait(lambda: event(index + 5, 'release'))
                        assert recovery_pid == pid and reason == 0 and 0 < count < 256 and finished > end
                        print(route, 'recovered after reconciliation', index // 3 + 2, 'tokens', count)
                        configure()
                        index += 3
                    index += 3
                finally:
                    server.shutdown()
                    thread.join()
    live_mutation(pid, index)


if __name__ == '__main__':
    if not __debug__:
        raise RuntimeError('K2 requires assertions')
    run()
