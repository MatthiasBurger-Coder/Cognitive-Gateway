"""Shared session qualification against shipped executables and real PostgreSQL."""
import concurrent.futures
import copy
import json
import hashlib
import time
import threading
import os
from pathlib import Path
import subprocess
import unittest
import uuid

import test_canonical_host as canonical
import test_qualification as existing
from jsonschema import Draft202012Validator

TRANSCRIPT_LOCK = threading.Lock()
V2 = existing.ROOT / 'schemas/codex/v2'
VALIDATORS = {name: Draft202012Validator(json.loads((V2 / (name + '.schema.json')).read_text()))
              for name in ('request', 'response', 'resource')}


class SessionFixture:
    setUp = existing.Qualification.setUp
    setup_project = existing.Qualification.setup_project
    prepare = canonical.CanonicalHost.prepare
    client = canonical.CanonicalHost.client

    def configure(self, consent=False, *, plan_for_intent=False):
        self.intent = json.loads((canonical.FIXTURE / 'intent.json').read_text())
        condition = self.intent['desired_state']['conditions'][0]
        condition.update(id='context-verified', subject='cg.context.projection.verified')
        self.intent['desired_state']['expression']['value'] = 'context-verified'
        self.prepare(scope='session-project-' + uuid.uuid4().hex,
                     intent=self.intent if plan_for_intent else None)
        mapping = self.admission['mappings'][0]
        # Distinct durable owner per case, stable across all CLI/MCP connections.
        mapping['session_id'] = 'owner-' + uuid.uuid4().hex
        self.launch[-1] = mapping['session_id']
        store = self.root / 'session-store'
        store.write_text(os.environ['CG_COGNITIVE_TEST_DATABASE'])
        store.chmod(0o600)
        ref = lambda name: {k: self.references[name][k] for k in ('id', 'revision', 'digest')}
        self.config = {'store_file': str(store), 'intent': self.intent,
                       'basis': {'scope': mapping['canonical_scope'], 'plan': ref('plan'),
                                 'step': 'step-condition.0', 'projection': ref('projection'), 'sources': []},
                       'execution': {'mode': 'DEVELOPMENT', 'profile': 'FULL_PATH'},
                       'max_actions': 3, 'max_retries': 1, 'ttl_ms': 300000,
                       'consent_required': consent, 'enabled': True, 'issuers': [mapping['principal']]}
        mapping['sessions'] = self.config
        self.save()

    def save(self):
        self.admission_path.write_text(json.dumps(self.admission))

    def request_v2(self, op, inputs):
        return {'schema_version': '2.0', 'scope': copy.deepcopy(self.request['scope']), 'operation': 'session.' + op,
                'correlation': {'request_id': 'qualification'},
                'execution': {'operating_mode': 'DEVELOPMENT', 'execution_profile': 'FULL_PATH'}, 'input': inputs}

    def retain(self, request, response, operation=None):
        destination = os.environ.get('CG_SESSION_EVIDENCE_DIR')
        if destination:
            path = Path(destination) / 'transitions.jsonl'
            with TRANSCRIPT_LOCK, path.open('a') as transcript:
                transcript.write(json.dumps({'scenario': self._testMethodName, 'operation': operation or request['operation'],
                                             'request': request, 'response': response}, sort_keys=True) + '\n')

    def cli(self, request, operation=None, bin_dir=existing.BIN):
        path = self.root / ('request-' + uuid.uuid4().hex + '.json')
        path.write_text(json.dumps(request))
        result = subprocess.run([str((bin_dir / 'cg-local').resolve()), '--operation', operation or request['operation'],
                                 '--request', str(path), *self.launch], env=canonical.CHILD_ENV,
                                capture_output=True, text=True, timeout=30)
        self.assertIn(result.returncode, (0, 1), result.stderr)
        response = json.loads(result.stdout)
        if operation not in ('session.authority', 'session.result'):
            VALIDATORS['response'].validate(response)
        self.retain(request, response, operation)
        return response

    def call(self, client, request):
        reply = client.exchange('tools/call', {'name': 'cg_' + request['operation'].replace('.', '_') + '_v2', 'arguments': request})
        self.assertIn('result', reply, reply)
        result = reply['result']
        VALIDATORS['response'].validate(result['structuredContent'])
        self.assertEqual(json.loads(result['content'][0]['text']), result['structuredContent'])
        self.retain(request, result['structuredContent'])
        return result['structuredContent']

    def start(self, command='start', client=None):
        request = self.request_v2('start', {'command_id': command, 'intent': {'kind': 'document', 'contract': 'cg.intent', 'contract_version': '1.0', 'document': self.intent}})
        result = self.cli(request) if client is None else self.call(client, request)
        self.assertEqual(result['status'], 'ok', result)
        return result

    def mutate(self, op, result, command, **fields):
        session = result['result']['session']
        return self.request_v2(op, {'session_id': session['session'], 'command_id': command,
                                   'expected_revision': session['revision'], **fields})

    def inspect(self, result):
        return self.request_v2('inspect', {'session_id': result['result']['session']['session']})

    def operator(self, result, decision):
        session = result['result']['session']
        request = {'session_id': session['session'], 'issuer': self.config['issuers'][0], 'decision': decision}
        if decision in ('approve', 'deny', 'withdraw') and session['pending'] is not None:
            request['pending'] = session['pending']
        return self.cli(request, 'session.authority')

    def read_evidence(self, client, result):
        reference = result['result']['session']['final_evidence']
        scope = self.request['scope']
        uri = f"cg://workspaces/{scope['workspace_id']}/projects/{scope['project_id']}/bindings/{scope['binding_id']}/references/{reference['id']}/{reference['revision']}/{reference['digest']}"
        resource = client.exchange('resources/read', {'uri': uri})
        self.assertIn('result', resource, resource)
        value = json.loads(resource['result']['contents'][0]['text'])
        VALIDATORS['resource'].validate(value)
        return value

    def result_uri(self, session):
        scope = self.request['scope']
        return (f"cg://workspaces/{scope['workspace_id']}/projects/{scope['project_id']}"
                f"/bindings/{scope['binding_id']}/sessions/{session['session']}/result/1.0")

    def assert_result(self, client, session, outcome):
        uri = self.result_uri(session)
        reply = client.exchange('resources/read', {'uri': uri})
        self.assertIn('result', reply, reply)
        document = json.loads(reply['result']['contents'][0]['text'])
        self.assertEqual(self.cli({'uri': uri}, 'session.result')['result'], document)
        self.assertEqual(document, {
            'contract': 'cg.session-result', 'contract_version': '1.0', 'session': session['session'],
            'run': session['run'], 'revision': session['revision'], 'state': session['state'],
            'outcome': outcome, 'partial': False, 'acknowledged_effects': 0,
            'verified_effect_steps': 0, 'final_evidence': session['final_evidence'],
        })


@unittest.skipUnless(os.environ.get('CG_COGNITIVE_TEST_DATABASE'), 'requires disposable PostgreSQL test host')
class SharedSessions(SessionFixture, unittest.TestCase):
    def test_session_check_advertises_v2_and_malformed_authority_is_rejected(self):
        self.configure(consent=True)
        executable = str((existing.BIN / 'cg-local').resolve())
        health = subprocess.run([executable, '--check', *self.launch], env=canonical.CHILD_ENV,
                                capture_output=True, timeout=30, check=True)
        self.assertEqual(json.loads(health.stdout)['session_schema_version'], '2.0')
        request = self.root / 'invalid-authority.json'
        request.write_text('{}')
        result = subprocess.run([executable, '--operation', 'session.authority',
                                 '--request', str(request), *self.launch],
                                env=canonical.CHILD_ENV, capture_output=True, timeout=30)
        self.assertEqual(result.returncode, 1)
        self.assertEqual(json.loads(result.stdout)['diagnostics'], [{'code': 'CG_INVALID_INPUT'}])

    def test_scoped_result_is_discoverable_and_read_only(self):
        self.configure(consent=True)
        client = self.client()
        templates = client.exchange('resources/templates/list')['result']['resourceTemplates']
        self.assertIn({'uriTemplate': 'cg://workspaces/{workspace_id}/projects/{project_id}'
                      '/bindings/{binding_id}/sessions/{session_id}/result/1.0',
                      'name': 'Session result', 'mimeType': 'application/json'}, templates)
        started = self.start(client=client)
        session = started['result']['session']
        self.assert_result(client, session, 'in_progress')
        uri = self.result_uri(session)
        scope = self.request['scope']
        for invalid in (uri.replace(f"/projects/{scope['project_id']}/", '/projects/foreign/'),
                        uri.replace(session['session'], 'unknown-session'), uri + '/extra'):
            with self.subTest(uri=invalid):
                reply = client.exchange('resources/read', {'uri': invalid})
                self.assertEqual(reply['error']['data']['code'], 'CG_SCOPE_DENIED')
                self.assertNotIn(invalid, json.dumps(reply))
                self.assertEqual(self.cli({'uri': invalid}, 'session.result')['diagnostics'],
                                 [{'code': 'CG_SCOPE_DENIED'}])
        self.assertEqual(self.cli({'uri': uri, 'extra': True}, 'session.result')['diagnostics'],
                         [{'code': 'CG_INVALID_INPUT'}])
        self.assertEqual(self.call(client, self.inspect(started))['result'], started['result'])
        pending = self.call(client, self.mutate('continue', started, 'pause'))
        self.assert_result(client, pending['result']['session'], 'blocked')
        cancelled = self.call(client, self.mutate('cancel', pending, 'stop'))
        self.assert_result(client, cancelled['result']['session'], 'cancelled')
        self.config['enabled'] = False
        self.save()
        self.assertEqual(client.exchange('resources/read', {'uri': uri})['error']['data']['code'],
                         'CG_SCOPE_DENIED')
        self.assertEqual(self.cli({'uri': uri}, 'session.result')['diagnostics'],
                         [{'code': 'CG_SCOPE_DENIED'}])

    def activate_solver_fixture(self):
        scope = self.admission['mappings'][0]['canonical_scope']
        binary = existing.BIN / 'cg-solver-profile'
        profile = json.loads(subprocess.check_output([binary, 'template', scope]))
        profile['enabled'] = True
        profile['candidates'][0]['binding'].update(
            variant='1.7b', runtime='ollama', quantization='q4_k_m',
            memory_mib=2048, artifact_sha256='a' * 64)
        env = dict(canonical.CHILD_ENV, CG_SOLVER_DATABASE=os.environ['CG_COGNITIVE_TEST_DATABASE'])
        subprocess.run([binary, 'activate', scope], input=json.dumps(profile),
                       text=True, capture_output=True, check=True, env=env)
        return binary, scope, env

    def test_solver_artifact_preview_and_execution(self):
        self.configure()
        started = self.start()
        selection = {'schema': 'solver-selection/v1', 'mode': 'auto', 'preview': True}
        preview = self.mutate('continue', started, 'preview', solver_selection=selection)
        self.assertEqual(self.cli(preview)['status'], 'error')
        wrong = self.mutate('continue', started, 'wrong-profile', solver_selection=selection)
        wrong['execution']['execution_profile'] = 'NORMAL_PATH'
        self.assertEqual(self.cli(wrong)['diagnostics'], [{'code': 'CG_INVALID_INPUT'}])
        reused = self.mutate('continue', started, 'start', solver_selection=selection)
        self.assertEqual(self.cli(reused)['diagnostics'], [{'code': 'CG_DUPLICATE_COMMAND'}])
        binary, scope, env = self.activate_solver_fixture()
        self.assertEqual(self.cli(preview)['status'], 'error')
        for origin in ('pi', 'codex'):
            self.config['artifact_solver_origin'] = origin
            self.save()
            client = self.client()
            try:
                result = self.call(client, preview)
                self.assertEqual(result['status'], 'ok', result)
                self.assertEqual(result, self.cli(preview))
                self.assertEqual(result['result']['session'], started['result']['session'])
                self.assertEqual(result['result']['budget'], started['result']['budget'])
                solver = result['result']['solver']
                self.assertEqual(solver['selected'], 'context-artifact')
                self.assertEqual(solver['attempts'], [])
                pin = dict(selection, mode='manual', candidate_id='local', preview=False)
                denied = self.call(client, self.mutate('continue', started, 'pinned', solver_selection=pin))
                self.assertEqual(denied['status'], 'error')
                self.assertEqual(denied['diagnostics'], [{'code': 'CG_SOLVER_PIN_CONFLICT'}])
                self.assertEqual(self.cli(preview), result)
                if origin == 'pi':
                    second = self.start('pi-artifact', client=client)
                    completed = self.call(client, self.mutate(
                        'continue', second, 'pi-compile', solver_selection=dict(selection, preview=False)))
                    self.assertEqual(completed['status'], 'ok', completed)
                    self.assertEqual(completed['result']['session']['state'], 'completed')
                    self.assertIsNone(completed['result']['solver']['attempts'][0]['observed'])
                    self.assert_result(client, completed['result']['session'], 'verified')
            finally:
                self.assertEqual(client.close(), 0)
        execute = self.mutate('continue', started, 'compile', solver_selection=dict(selection, preview=False))
        done = self.cli(execute)
        self.assertEqual(done['status'], 'ok', done)
        self.assertEqual(done['result']['session']['state'], 'completed')
        self.assertEqual(done['result']['budget']['actions'], 1)
        self.assertEqual(done['result']['solver']['attempts'], [
            {'ordinal': 1, 'candidate': 'context-artifact', 'observed': None, 'outcome': 'SUCCESS'}])
        self.assertEqual(self.cli(execute)['status'], 'error')
        terminal = self.mutate('continue', done, 'after-done', solver_selection=selection)
        self.assertEqual(self.cli(terminal)['diagnostics'], [{'code': 'CG_POLICY_DENIED'}])
        client = self.client()
        try:
            self.assert_result(client, done['result']['session'], 'verified')
        finally:
            self.assertEqual(client.close(), 0)

        pending = self.start('before-revoke')
        subprocess.run([binary, 'revoke', scope, '1'], check=True, capture_output=True, env=env)
        blocked = self.mutate('continue', pending, 'blocked', solver_selection=dict(selection, preview=False))
        self.assertEqual(self.cli(blocked)['status'], 'error')
        legacy = self.cli(self.mutate('continue', pending, 'ordinary'))
        self.assertEqual(legacy['status'], 'ok', legacy)
        self.assertEqual(legacy['result']['budget']['actions'], 1)

    def test_baseline_cli_mcp_restart_verified_evidence_and_replay(self):
        self.configure()
        client = self.client()
        tools = client.exchange('tools/list')['result']['tools']
        self.assertEqual(len(tools), 19)
        self.assertNotIn('cg_session_authority_v2', [t['name'] for t in tools])
        started = self.start(client=client)
        self.assertEqual(started['result']['session']['state'], 'runnable')
        self.assertEqual(client.close(), 0)
        continued = self.cli(self.mutate('continue', started, 'compile'))
        self.assertEqual(continued['status'], 'ok', continued)
        self.assertEqual(continued['result']['session']['state'], 'completed', continued)
        self.assertEqual(continued['result']['budget']['actions'], 1)
        reconnected = self.client()
        inspected = self.call(reconnected, self.inspect(continued))
        self.assertEqual(inspected, self.cli(self.inspect(continued)))
        self.assert_result(reconnected, inspected['result']['session'], 'verified')
        resource_value = self.read_evidence(reconnected, inspected)
        if os.environ.get('CG_SESSION_EVIDENCE_DIR'):
            (Path(os.environ['CG_SESSION_EVIDENCE_DIR']) / 'verified-evidence.resource.json').write_text(json.dumps(resource_value, indent=2) + '\n')
        document = resource_value['document']
        self.assertEqual(document['goal_outcome'], 'SATISFIED')
        self.assertEqual(document['facts'], ['artifact-verified'])
        self.assertEqual(document['evidence'], ['artifact-verification'])
        receipt = document['verification']
        self.assertEqual(receipt['basis'], self.config['basis'])
        for field in ('session', 'run', 'dispatch'):
            self.assertEqual(receipt[field], inspected['result']['session'][field])
        self.assertEqual(self.start_response('start')['diagnostics'][0]['code'], 'CG_DUPLICATE_COMMAND')
        outcome = self.cli(self.request_v2('inspect', {'command_id': 'compile'}))
        self.assertEqual(outcome['result']['session']['command_outcome']['command'], 'compile')
        self.assertEqual(outcome['result']['session']['state'], 'completed')
        self.assert_terminal(continued)
        next_task = self.start('new-task')
        for field in ('session', 'run'):
            self.assertNotEqual(next_task['result']['session'][field], continued['result']['session'][field])
        self.assertEqual(next_task['result']['session']['revision'], 1)
        duplicate = self.mutate('cancel', next_task, 'compile')
        self.assertEqual(self.cli(duplicate)['diagnostics'][0]['code'], 'CG_DUPLICATE_COMMAND')
        self.assertEqual(self.cli(self.inspect(next_task))['result'], next_task['result'])
        self.assertEqual(self.cli(self.inspect(continued))['result'], continued['result'])
        repeated = self.call(reconnected, self.mutate('continue', next_task, 'compile-again'))
        self.assertEqual(repeated['result']['session']['state'], 'completed')
        repeated_evidence = self.read_evidence(reconnected, repeated)['document']
        self.assertEqual(repeated_evidence['goal_outcome'], 'SATISFIED')
        self.assertEqual(repeated_evidence['verification']['artifact']['digest'], receipt['artifact']['digest'])

    def assert_terminal(self, terminal):
        for operation in ('continue', 'cancel'):
            with self.subTest(terminal=terminal['result']['session']['state'], operation=operation):
                request = self.mutate(operation, terminal, 'terminal-' + operation)
                self.assertEqual(self.cli(request)['diagnostics'][0]['code'], 'CG_INVALID_SESSION_STATE')
        self.assertEqual(self.cli(self.inspect(terminal))['result'], terminal['result'])

    def test_transport_health_does_not_require_a_working_session_store(self):
        self.configure()
        client = self.client()
        started = self.start(client=client)
        store = Path(self.config['store_file'])
        store.write_text(store.read_text().replace('dbname=cognitive_gateway', 'dbname=missing_session_probe'))
        health_uri = 'cg://runtime/health'
        health = client.exchange('resources/read', {'uri': health_uri})
        self.assertTrue(json.loads(health['result']['contents'][0]['text'])['healthy'])
        denied = self.call(client, self.inspect(started))
        self.assertEqual(denied['diagnostics'], [{'code': 'CG_STORAGE_UNAVAILABLE'}])

    @unittest.skipUnless(os.environ.get('CG_COGNITIVE_TEST_CONTAINER'), 'requires disposable Docker PostgreSQL host')
    def test_backup_restore_and_version_checks_preserve_scoped_session(self):
        self.configure()
        previous = Path(os.environ.get('CG_SESSION_PREVIOUS_BIN_DIR', existing.BIN))
        started = self.cli(self.request_v2('start', {
            'command_id': 'start',
            'intent': {'kind': 'document', 'contract': 'cg.intent', 'contract_version': '1.0', 'document': self.intent},
        }), bin_dir=previous)
        self.assertEqual(started['status'], 'ok', started)
        client = self.client()
        self.assertEqual(self.call(client, self.inspect(started))['result']['session']['state'], 'runnable')
        self.assertEqual(client.close(), 0)
        completed = self.cli(self.mutate('continue', started, 'compile-before-backup'), bin_dir=previous)
        self.assertEqual(completed['result']['session']['state'], 'completed')
        before_backup = self.cli(self.inspect(completed))
        trace = self.operator(completed, 'inspect-trace')['result']
        self.assertEqual(trace['contract'], 'cg.session-trace')
        self.assertEqual(trace['session'], completed['result']['session']['session'])
        self.assertEqual(trace['evidence'], completed['result']['session']['final_evidence'])
        self.assertEqual(trace['steps'], [{'step': 'step-condition.0', 'model': None, 'tool': None}])

        container = os.environ['CG_COGNITIVE_TEST_CONTAINER']
        restored_db = 'restore_' + uuid.uuid4().hex
        def db(*args, payload=None):
            return subprocess.run(['docker', 'exec', '-i', container, *args], input=payload,
                                  capture_output=True, timeout=30, check=True).stdout
        backup = db('pg_dump', '-U', 'cognitive_gateway', '-d', 'cognitive_gateway', '-Fc')
        db('createdb', '-U', 'cognitive_gateway', restored_db)
        db('pg_restore', '-U', 'cognitive_gateway', '--exit-on-error', '-d', restored_db, payload=backup)
        store = Path(self.config['store_file'])
        connection = store.read_text()
        self.assertIn('dbname=cognitive_gateway', connection)
        store.write_text(connection.replace('dbname=cognitive_gateway', 'dbname=' + restored_db))
        subprocess.run(['docker', 'restart', '--time', '10', container], capture_output=True, timeout=30, check=True)
        for _ in range(30):
            ready = subprocess.run(['docker', 'exec', container, 'pg_isready', '-U', 'cognitive_gateway',
                                    '-d', restored_db], capture_output=True, timeout=5)
            if ready.returncode == 0:
                break
            time.sleep(0.5)
        else:
            self.fail('restored database did not become ready after restart')

        reconnected = self.client()
        restored = self.call(reconnected, self.inspect(completed))
        self.assertEqual(restored, self.cli(self.inspect(completed)))
        self.assertEqual(restored['result'], before_backup['result'])
        evidence = self.read_evidence(reconnected, restored)
        self.assertEqual(evidence['reference'], trace['evidence'])
        stale = self.mutate('continue', started, 'stale-after-restore')
        self.assertEqual(self.cli(stale)['diagnostics'], [{'code': 'CG_STALE_REVISION'}])
        request = self.inspect(completed)
        request['scope']['project_id'] = 'foreign-project'
        self.assertEqual(self.cli(request)['diagnostics'], [{'code': 'CG_SCOPE_DENIED'}])
        request = self.inspect(completed)
        request['schema_version'] = '3.0'
        bad_version = self.call(reconnected, request)
        self.assertEqual(bad_version['diagnostics'], [{'code': 'CG_UNSUPPORTED_VERSION'}])
        self.config['issuers'] = []
        self.save()
        revoked = {'session_id': trace['session'], 'issuer': self.admission['mappings'][0]['principal'],
                   'decision': 'inspect-trace'}
        self.assertEqual(self.cli(revoked, 'session.authority')['diagnostics'], [{'code': 'CG_POLICY_DENIED'}])

    def start_response(self, command):
        return self.cli(self.request_v2('start', {'command_id': command, 'intent': {'kind': 'document', 'contract': 'cg.intent', 'contract_version': '1.0', 'document': self.intent}}))

    def test_registered_semantic_capture_revalidates_exact_target_before_consent(self):
        self.configure(consent=True)
        text = 'Inspect the service we discussed'
        self.intent['original_input'] = {'kind': 'INLINE', 'value': text}
        scope = self.config['basis']['scope']
        fixture = existing.ROOT / 'tests/fixtures/interpretation-v1/pronoun.json'
        capture = json.loads(fixture.read_text().replace('project-p', scope))
        now = int(time.time())
        capture.update(captured_at=now - 1, expires_at=now + 600)
        binding = capture['binding']
        binding['input']['digest'] = hashlib.sha256(text.encode()).hexdigest()
        binding['host_basis']['digest'] = self.config['basis']['plan']['digest'].removeprefix('sha256:')
        binding['task']['id'] = self.intent['id']
        for pin in capture['basis_refs']:
            if pin['id'] == 'input':
                pin.update(binding['input'])
            if pin['id'] == 'task':
                pin.update(binding['task'])
            if pin['id'] == 'host':
                pin.update(binding['host_basis'])
        chosen = capture['relevant_facts'][0]
        chosen['valid_until'] = now + 600
        other = copy.deepcopy(chosen)
        other['id'] = 'another-focus'
        other['provenance']['id'] = other['id']
        other['value']['value']['reference']['id'] = 'B'
        capture['relevant_facts'].append(other)
        self.config['semantic_clarification'] = {
            'capture': capture, 'field': chosen['field'], 'target': chosen['value']['value'],
        }
        profile = self.config['semantic_clarification']
        for key, value, diagnostic in (
            ('field', 'unmapped-field', 'CG_INVALID_INPUT'),
            ('target', {**profile['target'], 'reference': {**profile['target']['reference'],
                         'scope': 'foreign-project'}}, 'CG_SCOPE_DENIED'),
        ):
            with self.subTest(field=key):
                self.config['semantic_clarification'] = {**profile, key: value}
                self.save()
                self.assertEqual(self.start_response('start-' + key)['diagnostics'],
                                 [{'code': diagnostic}])
        for pin in ('input', 'host_basis'):
            with self.subTest(pin=pin):
                drifted = copy.deepcopy(capture)
                drifted['binding'][pin]['digest'] = '0' * 64
                self.config['semantic_clarification'] = {**profile, 'capture': drifted}
                self.save()
                self.assertEqual(self.start_response('start-' + pin.replace('_', '-'))['diagnostics'],
                                 [{'code': 'CG_STALE_REVISION'}])
        stale = {**capture, 'captured_at': now - 60, 'expires_at': now - 1}
        self.config['semantic_clarification'] = {**profile, 'capture': stale}
        self.save()
        self.assertEqual(self.start_response('start-expired-capture')['diagnostics'],
                         [{'code': 'CG_STALE_REVISION'}])
        certain = {**capture, 'relevant_facts': [chosen]}
        self.config['semantic_clarification'] = {**profile, 'capture': certain}
        self.save()
        self.assertEqual(self.start_response('start-without-question')['diagnostics'],
                         [{'code': 'CG_INVALID_INPUT'}])
        self.config['semantic_clarification'] = profile
        original_input = self.intent.pop('original_input')
        self.save()
        self.assertEqual(self.start_response('start-without-text')['diagnostics'],
                         [{'code': 'CG_INVALID_INPUT'}])
        self.intent['original_input'] = original_input
        self.save()

        client = self.client()
        started = self.start(client=client)
        self.assertEqual(started['result']['session']['state'], 'pending_clarification')
        question = started['result']['interaction']['payload']['questions'][0]
        self.assertEqual(question['diagnostic'], 'SEM_AMBIGUOUS_REFERENCE')
        self.assertEqual(client.close(), 0)
        client = self.client()
        pending = started['result']['session']['pending']['id']
        answer = {'contract': 'cg.clarification-answer', 'contract_version': '2.0',
                  'question_id': question['id'], 'value': other['value']}
        request = self.mutate('clarify', started, 'resolve-target', pending_id=pending, answer=answer)
        self.assertEqual(self.call(client, request)['diagnostics'], [{'code': 'CG_INVALID_INPUT'}])
        self.assertEqual(self.call(client, self.inspect(started))['result'], started['result'])
        answer['value'] = chosen['value']
        previous_revision = capture['revision']
        capture['revision'] = 'updated-capture'
        self.save()
        self.assertEqual(self.call(client, request)['diagnostics'], [{'code': 'CG_STALE_REVISION'}])
        capture['revision'] = previous_revision
        self.save()
        resolved = self.call(client, request)
        self.assertEqual(resolved['result']['session']['state'], 'runnable')

        profile = self.config.pop('semantic_clarification')
        self.save()
        advance = self.mutate('continue', resolved, 'seek-consent')
        self.assertEqual(self.call(client, advance)['diagnostics'], [{'code': 'CG_UNSUPPORTED_CAPABILITY'}])
        self.config['semantic_clarification'] = profile
        self.save()
        consent = self.call(client, advance)
        self.assertEqual(consent['result']['session']['state'], 'pending_consent')
        self.assertEqual(consent['result']['budget']['actions'], 0)
        issued = self.operator(consent, 'approve')
        approved = self.call(client, self.mutate(
            'approve', consent, 'approve', pending_id=consent['result']['session']['pending']['id'],
            consent={'contract': 'cg.consent-record', 'contract_version': '2.0',
                     'reference': issued['result']['reference']},
        ))
        completed = self.call(client, self.mutate('continue', approved, 'compile'))
        self.assertEqual(completed['result']['session']['state'], 'completed')
        self.assertEqual(self.read_evidence(client, completed)['document']['goal_outcome'], 'SATISFIED')

    def test_persisted_consent_restart_exact_reference_and_single_use(self):
        self.configure(consent=True)
        started = self.start()
        pending = self.cli(self.mutate('continue', started, 'pause'))
        self.assertEqual(pending['status'], 'ok', pending)
        self.assertEqual(pending['result']['session']['state'], 'pending_consent')
        self.assertEqual(pending['result']['budget']['actions'], 0)
        early = self.mutate('continue', pending, 'run')
        self.assertEqual(self.cli(early)['diagnostics'][0]['code'], 'CG_INVALID_SESSION_STATE')
        pending_id = pending['result']['session']['pending']['id']
        proposed = self.mutate('approve', pending, 'approve', pending_id=pending_id,
                               consent={'contract': 'cg.consent-record', 'contract_version': '2.0',
                                        'reference': {'id': 'claimed-grant', 'revision': '1',
                                                      'digest': 'sha256:' + '0' * 64}})
        client = self.client()
        self.assertEqual(self.call(client, proposed)['diagnostics'][0]['code'], 'CG_SESSION_UNAVAILABLE')
        proposed['input']['consent']['granted'] = True
        self.assertEqual(self.call(client, proposed)['diagnostics'][0]['code'], 'CG_INVALID_INPUT')
        self.assertEqual(self.cli(self.inspect(pending))['result'], pending['result'])
        issued = self.operator(pending, 'approve')
        self.assertEqual(issued['status'], 'ok', issued)
        reference = issued['result']['reference']
        approve = self.mutate('approve', pending, 'approve', pending_id=pending_id,
                              consent={'contract': 'cg.consent-record', 'contract_version': '2.0', 'reference': reference})
        wrong = copy.deepcopy(approve)
        wrong['input']['consent']['reference']['digest'] = 'sha256:' + '0' * 64
        self.assertEqual(self.cli(wrong)['status'], 'error')
        accepted = self.cli(approve)
        self.assertEqual(accepted['status'], 'ok', accepted)
        self.assertEqual(accepted['result']['session']['state'], 'runnable')
        self.assertEqual(self.cli(approve)['diagnostics'][0]['code'], 'CG_DUPLICATE_COMMAND')
        done = self.call(self.client(), self.mutate('continue', accepted, 'run'))
        self.assertEqual(done['result']['session']['state'], 'completed', done)
        self.assertEqual(self.operator(done, 'withdraw')['status'], 'ok')
        self.assertEqual(self.cli(self.inspect(done))['result'], done['result'])

    def test_competing_processes_cancel_eof_scope_and_budget(self):
        self.configure()
        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            starts = list(pool.map(self.start_response, ('start', 'start')))
        self.assertCountEqual([response['status'] for response in starts], ['ok', 'error'], starts)
        started, = [response for response in starts if response['status'] == 'ok']
        refused, = [response for response in starts if response['status'] == 'error']
        self.assertEqual(refused['diagnostics'][0]['code'], 'CG_DUPLICATE_COMMAND')
        self.assertEqual(self.cli(self.request_v2('inspect', {'command_id': 'start'}))['result'], started['result'])
        requests = [self.mutate('continue', started, 'runner-' + str(i)) for i in range(2)]
        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            outcomes = list(pool.map(self.cli, requests))
        self.assertEqual(sum(r['status'] == 'ok' for r in outcomes), 1, outcomes)
        inspected = self.cli(self.inspect(started))
        self.assertEqual(inspected['result']['budget']['actions'], 1)
        second = self.start('second')
        client = self.client()
        self.call(client, self.inspect(second))
        client.close()
        self.assertEqual(self.cli(self.inspect(second))['result']['session']['state'], 'runnable')
        cancelled = self.cli(self.mutate('cancel', second, 'stop'))
        self.assertEqual(cancelled['result']['session']['state'], 'cancelled')
        self.assertEqual(cancelled['result']['budget']['actions'], 0)
        self.assert_terminal(cancelled)
        foreign = self.inspect(second)
        foreign['scope']['workspace_id'] = 'foreign'
        self.assertEqual(self.cli(foreign)['diagnostics'][0]['code'], 'CG_SCOPE_DENIED')
        self.config['max_actions'] = 0
        self.save()
        self.assertEqual(self.start_response('limited')['diagnostics'][0]['code'], 'CG_LIMIT_EXCEEDED')

    def test_stale_and_foreign_owner_mutations_leave_the_journal_unchanged(self):
        self.configure()
        started = self.start()
        request = self.mutate('cancel', started, 'cancel')
        stale = copy.deepcopy(request)
        stale['input']['expected_revision'] += 1
        self.assertEqual(self.cli(stale)['diagnostics'][0]['code'], 'CG_STALE_REVISION')
        mapping = self.admission['mappings'][0]
        original_owner = mapping['session_id']
        mapping['session_id'] = self.launch[-1] = 'foreign-owner'
        self.save()
        try:
            self.assertEqual(self.cli(request)['diagnostics'][0]['code'], 'CG_SCOPE_DENIED')
            foreign_result = self.cli({'uri': self.result_uri(started['result']['session'])}, 'session.result')
            self.assertEqual(foreign_result['diagnostics'], [{'code': 'CG_SCOPE_DENIED'}])
            self.assertEqual(self.cli(self.request_v2('inspect', {'command_id': 'start'}))['diagnostics'][0]['code'],
                             'CG_SESSION_UNAVAILABLE')
        finally:
            mapping['session_id'] = self.launch[-1] = original_owner
            self.save()
        self.assertEqual(self.cli(self.inspect(started))['result'], started['result'])
        self.assertEqual(self.cli(request)['result']['session']['state'], 'cancelled')

    def test_denial_withdrawal_current_policy_and_unrelated_goal(self):
        self.configure(consent=True)
        for decision in ('deny', 'withdraw'):
            pending = self.cli(self.mutate('continue', self.start(decision), decision + '-pause'))
            stale = copy.deepcopy(pending)
            stale['result']['session']['pending']['issued_revision'] -= 1
            self.assertEqual(self.operator(stale, decision)['diagnostics'][0]['code'], 'CG_INVALID_INTERACTION')
            if decision == 'withdraw':
                self.assertEqual(self.operator(pending, 'approve')['status'], 'ok')
            issued = self.operator(pending, decision)
            self.assertEqual(issued['status'], 'ok', issued)
            failed = self.cli(self.inspect(pending))
            self.assertEqual(failed['result']['session']['state'], 'failed')
            self.assert_terminal(failed)
        client = self.client()
        started = self.start('policy', client=client)
        self.admission['mappings'][0]['canonical']['policy']['steps']['step-condition.0']['authorizations'] = {}
        self.save()
        denied = self.mutate('continue', started, 'policy-denied')
        self.assertEqual(self.call(client, denied)['diagnostics'][0]['code'], 'CG_POLICY_DENIED')
        self.assertEqual(self.cli(denied)['diagnostics'][0]['code'], 'CG_POLICY_DENIED')
        self.assertEqual(self.call(client, self.inspect(started))['result'], started['result'])
        unrelated = copy.deepcopy(self.intent)
        unrelated['desired_state']['conditions'][0]['subject'] = 'architecture.clean'
        request = self.request_v2('start', {'command_id': 'unrelated', 'intent': {'kind': 'document', 'contract': 'cg.intent', 'contract_version': '1.0', 'document': unrelated}})
        self.assertEqual(self.cli(request)['diagnostics'][0]['code'], 'CG_UNSUPPORTED_CAPABILITY')

    def add_sources(self):
        for name in ('source-a', 'source-b'):
            document = {'id': name, 'kind': 'knowledge', 'content': 'An admitted source for the task',
                        'scope': self.config['basis']['scope'], 'step': 'step-condition.0', 'source': 'fixture://' + name,
                        'revision': '1', 'quality': {'trust': 'RETRIEVED_CONTENT', 'sensitivity': 'PUBLIC',
                        'confidence': {'kind': 'UNKNOWN'}, 'conflict': 'NONE', 'freshness': 'FRESH', 'uncertainty': 'NONE'},
                        'rationale': 'Task source alternative', 'evidence': [], 'validation': None}
            digest = 'sha256:' + hashlib.sha256(json.dumps(document, sort_keys=True, separators=(',', ':')).encode()).hexdigest()
            reference = {'id': name, 'revision': '1', 'digest': digest}
            wire = {**reference, 'contract': 'cg.context-fragment', 'contract_version': '1.0'}
            self.config['basis']['sources'].append(reference)
            self.admission['mappings'][0]['resources'].append({'schema_version': '1.0', 'scope': self.request['scope'],
                'reference': wire, 'document': document, 'provenance': [{'reference': wire, 'source_id': name,
                'source_revision': '1', 'freshness': 'current', 'sensitivity': 'PUBLIC', 'lineage': []}]})
        self.save()

    def test_clarification_is_a_real_input_choice_and_never_consent(self):
        self.configure(consent=True)
        self.add_sources()
        started = self.start()
        self.assertEqual(started['result']['session']['state'], 'pending_clarification')
        self.assertEqual(started['result'], self.cli(self.inspect(started))['result'])
        source = self.config['basis']['sources'][1]
        clarify = self.mutate('clarify', started, 'answer', pending_id=started['result']['session']['pending']['id'],
                             answer={'contract': 'cg.clarification-answer', 'contract_version': '2.0', 'selected_source': source})
        wrong = copy.deepcopy(clarify)
        wrong['input']['pending_id'] = 'wrong'
        self.assertEqual(self.cli(wrong)['diagnostics'][0]['code'], 'CG_INVALID_INTERACTION')
        wrong = copy.deepcopy(clarify)
        wrong['input']['answer']['selected_source']['digest'] = 'sha256:' + '0' * 64
        self.assertEqual(self.cli(wrong)['diagnostics'][0]['code'], 'CG_INVALID_INPUT')
        answered = self.call(self.client(), clarify)
        self.assertEqual(answered['result']['session']['state'], 'runnable', answered)
        self.assertEqual(self.cli(clarify)['diagnostics'][0]['code'], 'CG_DUPLICATE_COMMAND')
        pending = self.cli(self.mutate('continue', answered, 'after-answer'))
        self.assertEqual(pending['result']['session']['state'], 'pending_consent')
        self.assertEqual(pending['result']['budget']['actions'], 0)
        self.assertEqual(self.cli(clarify)['diagnostics'][0]['code'], 'CG_DUPLICATE_COMMAND')
        issued = self.operator(pending, 'approve')['result']['reference']
        accepted = self.cli(self.mutate('approve', pending, 'permission', pending_id=pending['result']['session']['pending']['id'],
                        consent={'contract': 'cg.consent-record', 'contract_version': '2.0', 'reference': issued}))
        done = self.cli(self.mutate('continue', accepted, 'selected-compile'))
        self.assertEqual(done['result']['session']['state'], 'completed', done)

    def test_changed_action_invalidates_consent_and_expired_reply_cannot_resume(self):
        self.configure(consent=True)
        started = self.start()
        pending = self.cli(self.mutate('continue', started, 'pause'))
        issued = self.operator(pending, 'approve')['result']['reference']
        approve = self.mutate('approve', pending, 'permission', pending_id=pending['result']['session']['pending']['id'],
                             consent={'contract': 'cg.consent-record', 'contract_version': '2.0', 'reference': issued})
        self.config['consent_required'] = False
        self.save()
        self.assertEqual(self.cli(approve)['diagnostics'][0]['code'], 'CG_INVALID_INTERACTION')
        invalidated = self.cli(self.inspect(pending))['result']
        self.assertEqual(invalidated['session']['state'], 'failed')
        self.assertEqual(invalidated['session']['revision'], pending['result']['session']['revision'] + 1)
        self.assertEqual(invalidated['budget'], pending['result']['budget'])
        self.config['consent_required'] = True
        self.save()
        self.assertEqual(self.cli(approve)['diagnostics'][0]['code'], 'CG_STALE_REVISION')
        self.config['ttl_ms'] = 2000
        self.save()
        started = self.start('expiry')
        pending = self.cli(self.mutate('continue', started, 'expiry-pause'))
        issued = self.operator(pending, 'approve')['result']['reference']
        time.sleep(2.1)
        expired = self.cli(self.mutate('approve', pending, 'expired', pending_id=pending['result']['session']['pending']['id'],
                       consent={'contract': 'cg.consent-record', 'contract_version': '2.0', 'reference': issued}))
        self.assertEqual(expired['diagnostics'][0]['code'], 'CG_EXPIRED_INTERACTION')
        self.assertEqual(self.cli(self.inspect(pending))['result']['session']['state'], 'pending_consent')
        self.assertEqual(self.operator(pending, 'recover')['result']['session']['state'], 'failed')

    def sql(self, statement):
        result = subprocess.run(['docker', 'exec', '-i', os.environ['CG_COGNITIVE_TEST_CONTAINER'],
                                'psql', '-X', '-At', '-v', 'ON_ERROR_STOP=1', '-U', 'cognitive_gateway', '-d', 'cognitive_gateway'],
                                input=statement, text=True, capture_output=True, timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

    def test_postgres_failure_after_artifact_commit_recovery_fences_without_redispatch(self):
        self.configure()
        started = self.start()
        inflight = [started] + [self.start(f'slot-{i}') for i in range(2, 9)]
        waiting = self.start('waiting-for-slot')
        retry = self.mutate('continue', waiting, 'resume-after-overload')
        scope = self.config['basis']['scope']
        self.sql(f"""CREATE FUNCTION cg_session_test_fail() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN IF NEW.scope='{scope}' AND NEW.kind='task-sessions-v2' AND EXISTS(
                SELECT 1 FROM jsonb_array_elements(NEW.payload::jsonb->'sessions') s
                WHERE s->'checkpoint'->'snapshot'->>'state'='completed')
            THEN RAISE EXCEPTION 'qualification completion commit failure'; END IF; RETURN NEW; END $$;
            CREATE TRIGGER cg_session_test_fail BEFORE UPDATE ON cg_cognitive_journals FOR EACH ROW EXECUTE FUNCTION cg_session_test_fail();""")
        try:
            for index, task in enumerate(inflight):
                failed = self.cli(self.mutate('continue', task, f'crash-after-artifact-{index}'))
                self.assertEqual(failed['diagnostics'], [{'code': 'CG_STORAGE_UNAVAILABLE'}])
                claimed = self.cli(self.inspect(task))['result']
                self.assertEqual(claimed['session']['state'], 'dispatching')
                self.assertEqual(claimed['budget']['actions'], 1)
        finally:
            self.sql('DROP TRIGGER cg_session_test_fail ON cg_cognitive_journals; DROP FUNCTION cg_session_test_fail();')
        client = self.client()
        self.assertEqual(self.call(client, retry)['diagnostics'], [{'code': 'CG_LIMIT_EXCEEDED'}])
        self.assertEqual(self.cli(self.inspect(waiting))['result'], waiting['result'])
        outcome = self.request_v2('inspect', {'command_id': retry['input']['command_id']})
        self.assertEqual(self.cli(outcome)['diagnostics'], [{'code': 'CG_SESSION_UNAVAILABLE'}])
        # Inspect remains pure and a live lease prevents takeover.
        last_claim = self.cli(self.inspect(inflight[-1]))
        self.assertEqual(self.operator(last_claim, 'recover')['diagnostics'][0]['code'], 'CG_INVALID_SESSION_STATE')
        self.assertEqual(last_claim, self.cli(self.inspect(inflight[-1])))
        pending = self.cli(self.inspect(started))
        time.sleep(30.1)
        recovered = self.operator(pending, 'recover')
        self.assertEqual(recovered['status'], 'ok', recovered)
        self.assertEqual(recovered['result']['session']['state'], 'completed')
        final = self.cli(self.inspect(started))
        budget = pending['result']['budget']
        self.assertEqual(final['result']['budget'], dict(budget, retries=budget['retries'] + 1))
        self.assertEqual(self.cli(self.mutate('continue', pending, 'old-host'))['diagnostics'][0]['code'], 'CG_STALE_REVISION')
        resumed = self.call(client, retry)['result']
        self.assertEqual(resumed['session']['state'], 'completed')
        self.assertEqual(resumed['budget']['actions'], 1)

    def test_v2_discovery_strict_wire_and_current_host_denials(self):
        self.configure()
        client = self.client()
        listed = client.exchange('resources/list')['result']['resources']
        self.assertEqual(sum(r['uri'].startswith('cg://contracts/2.0/') for r in listed), 6)
        for name in ('catalog', 'common.schema.json', 'request.schema.json', 'response.schema.json', 'resource.schema.json', 'catalog.schema.json'):
            reply = client.exchange('resources/read', {'uri': 'cg://contracts/2.0/' + name})
            self.assertIn('result', reply)
            self.assertEqual(json.loads(reply['result']['contents'][0]['text']), json.loads((V2 / ('catalog.json' if name == 'catalog' else name)).read_text()))
        self.assertIn('error', client.exchange('resources/read', {'uri': 'cg://contracts/2.0/unknown'}))
        started = self.start()
        for field, value in (
            ('observations', [{'subject': 'cg.context.projection.verified', 'value': True}]),
            ('model_proposal', {'goal_outcome': 'SATISFIED'}),
        ):
            with self.subTest(field=field):
                forged = self.mutate('continue', started, 'injected-input', **{field: value})
                self.assertEqual(self.call(client, forged)['diagnostics'][0]['code'], 'CG_INVALID_INPUT')
        self.assertEqual(self.call(client, self.inspect(started))['result'], started['result'])
        semantic_start = self.request_v2('start', {
            'command_id': 'semantic-start',
            'intent': {'kind': 'text', 'text': 'Compile the context artifact'},
        })
        self.assertEqual(self.call(client, semantic_start)['diagnostics'][0]['code'], 'CG_INVALID_INPUT')
        rejected = self.call(client, self.request_v2('inspect', {'command_id': 'semantic-start'}))
        self.assertEqual(rejected['diagnostics'][0]['code'], 'CG_SESSION_UNAVAILABLE')
        invalid = self.inspect(started)
        invalid['input']['unknown'] = True
        self.assertEqual(self.call(client, invalid)['diagnostics'][0]['code'], 'CG_INVALID_INPUT')
        invalid = self.inspect(started)
        invalid['schema_version'] = '1.0'
        self.assertEqual(self.call(client, invalid)['diagnostics'][0]['code'], 'CG_UNSUPPORTED_VERSION')
        # A frozen v1 tool name cannot invoke the new version's real mutations.
        reply = client.exchange('tools/call', {'name': 'cg_session_cancel_v1', 'arguments': self.mutate('cancel', started, 'alias')})
        self.assertEqual(reply['result']['structuredContent']['diagnostics'][0]['code'], 'CG_UNSUPPORTED_VERSION')
        wrong = self.inspect(started)
        wrong['execution']['execution_profile'] = 'NORMAL_PATH'
        self.assertEqual(self.cli(wrong)['diagnostics'][0]['code'], 'CG_INVALID_INPUT')
        wrong = self.mutate('continue', started, 'wrong-profile')
        wrong['execution']['execution_profile'] = 'NORMAL_PATH'
        self.assertEqual(self.cli(wrong)['diagnostics'][0]['code'], 'CG_INVALID_INPUT')
        self.config['issuers'] = []
        self.save()
        self.assertEqual(self.cli({'session_id': started['result']['session']['session'], 'issuer': self.admission['mappings'][0]['principal'], 'decision': 'approve'}, 'session.authority')['diagnostics'][0]['code'], 'CG_POLICY_DENIED')
        self.assertEqual(self.cli({'session_id': started['result']['session']['session'], 'issuer': 'foreign', 'decision': 'approve'}, 'session.authority')['diagnostics'][0]['code'], 'CG_POLICY_DENIED')
        self.config['enabled'] = False
        self.save()
        self.assertEqual(self.call(client, self.inspect(started))['diagnostics'][0]['code'], 'CG_POLICY_DENIED')
        self.assertEqual(len(self.client().exchange('tools/list')['result']['tools']), 13)
        self.assertEqual(self.cli(self.inspect(started))['diagnostics'][0]['code'], 'CG_UNSUPPORTED_CAPABILITY')
        self.config['enabled'] = True
        self.config['ttl_ms'] = 0
        self.save()
        self.assertEqual(self.start_response('zero-ttl')['diagnostics'][0]['code'], 'CG_LIMIT_EXCEEDED')
        self.config['ttl_ms'] = 300000
        self.config['basis']['step'] = 'changed-step'
        self.save()
        self.assertEqual(self.cli(self.mutate('continue', started, 'changed-basis'))['diagnostics'][0]['code'], 'CG_STALE_REVISION')
        self.config['basis']['step'] = 'step-condition.0'
        original_plan = self.config['basis']['plan']['digest']
        self.config['basis']['plan']['digest'] = 'sha256:' + '0' * 64
        self.save()
        self.assertEqual(self.start_response('wrong-plan')['diagnostics'][0]['code'], 'CG_STALE_REVISION')
        self.config['basis']['plan']['digest'] = original_plan
        self.config['store_file'] = 'relative'
        self.save()
        self.assertEqual(self.cli(self.inspect(started))['diagnostics'][0]['code'], 'CG_INVALID_INPUT')
        self.config['store_file'] = str(self.root / 'missing-store')
        self.save()
        self.assertEqual(self.cli(self.inspect(started))['diagnostics'][0]['code'], 'CG_SESSION_UNAVAILABLE')


if __name__ == '__main__':
    unittest.main()
