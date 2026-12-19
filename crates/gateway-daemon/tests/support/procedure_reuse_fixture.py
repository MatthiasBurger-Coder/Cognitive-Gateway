"""Exercise approved reuse over two independent controlled Git writes."""
import copy
import hashlib
import json
import os
from pathlib import Path
import subprocess

import complete_before_session as before
import effect_connector_fixture as native


def retained(journal, reference):
    row = next(item for item in journal['records'] if item['reference'] == reference)
    return json.loads(bytes(row['bytes']))


def observed_records(journal, reference, phase):
    record = retained(journal, reference)
    snapshot = record['snapshot'] if phase == 'before' else record
    return json.loads(snapshot['data']['acquisitions'][0]['observation']['records'])


def claims(records, subject):
    fact = next(item for item in records['facts'] if item['subject'] == subject)
    evidence = next(item for item in records['evidence']
                    if {'fact': fact['id'], 'relation': 'SUPPORTS'} in item['links'])
    return fact, evidence['id']


def ordered_digest(document):
    # CG-24 hashes typed serde struct fields in declaration order. The fixtures
    # below preserve that order and the actual evaluator checks the result.
    encoded = json.dumps(document, separators=(',', ':'), ensure_ascii=False).encode()
    return hashlib.sha256(encoded).hexdigest()


def approved_procedure(root, scope, config, finished, experience):
    journal = before.journal(scope)
    cp = journal['sessions'][0]['checkpoint']
    pre = observed_records(journal, cp['prepared_before']['record'], 'before')
    post = observed_records(journal, cp['effect_claim']['after']['record'], 'after')
    subject = 'state.second'
    fact, requirement = claims(pre, subject)
    _, verification = claims(post, subject)
    template = before.legacy.ROOT / 'tests/fixtures/procedure-evaluation-v1'
    procedure = json.loads((template / 'procedure.json').read_text())
    procedure['fingerprint'].update(scope=scope, signals=[
        {'kind': 'OPERATING_MODE', 'value': 'DEVELOPMENT'},
        {'kind': 'FACT', 'value': fact['id']},
    ])
    proof = finished['final_evidence']
    procedure['experience'][0]['memory'].update(
        scope=scope, id=experience['experience'], revision=experience['revision'],
        source_snapshot=proof['id'], source_digest=proof['digest'].removeprefix('sha256:'),
    )
    resources = {r['reference']['id']: r['document'] for r in config['resources']}
    process = resources['projection']['process']
    procedure['steps'][0].update(process={key: process[key] for key in ('id', 'version', 'digest')},
                                 capability=native.CAPABILITY, policy='inspect-policy')
    procedure['required_observations'] = fact['observations']
    procedure['required_evidence'] = [requirement]
    procedure['verification_evidence'] = [verification]
    procedure.pop('digest')
    procedure['digest'] = ordered_digest(procedure)
    dataset = json.loads((template / 'historical.json').read_text())
    for case in dataset['cases']:
        snapshot = case['snapshot']
        snapshot.update(scope=scope, signals=procedure['fingerprint']['signals'],
                        observations={key: 'PRESENT' for key in procedure['required_observations']},
                        evidence={requirement: 'PRESENT'}, verification={verification: 'PRESENT'},
                        experience={experience['experience']: 'PRESENT'})
        snapshot['steps'][0].update(procedure['steps'][0])
        case['snapshot_digest'] = ordered_digest(snapshot)
    procedure_file = root / 'reuse-procedure.json'
    procedure_file.write_bytes(before.encoded(procedure))
    dataset_file = root / 'reuse-evaluation.json'
    dataset_file.write_bytes(before.encoded(dataset))
    simulation = subprocess.run([str(before.BIN / 'cg'), 'simulate', '--procedure', str(procedure_file),
                                 '--dataset', str(dataset_file), '--runtime-version', 'controlled-fixture', '--json'],
                                capture_output=True, text=True, timeout=30)
    assert simulation.returncode == 0, (simulation.stdout, simulation.stderr)
    evaluation = json.loads(simulation.stdout)
    assert evaluation['report']['passed'], evaluation['report']
    version = {key: procedure[key] for key in ('id', 'version', 'digest')}
    execution = {'id': 'fixture-canary', 'scope': scope, 'cohort': 'fixture', 'mode': 'CANARY'}
    commands = [
        dict(kind='DISCOVER', procedure=procedure, discovery_evidence=proof['id']),
        dict(kind='ADVANCE', procedure=version, **{'from': 'DISCOVERED', 'to': 'CANDIDATE'}, evidence=proof['id']),
        dict(kind='ADVANCE', procedure=version, **{'from': 'CANDIDATE', 'to': 'VALIDATED'}, evidence=proof['id']),
        dict(kind='EVALUATE', procedure=version, bundle=evaluation),
        dict(kind='APPROVE', procedure=version, evaluation_digest=evaluation['digest']),
        dict(kind='START_CANARY', procedure=version, boundary={
            'scope': scope, 'cohorts': ['fixture'], 'starts_at': 15, 'ends_at': 100,
            'max_executions': 2, 'max_failures': 0, 'required_successes': 1,
        }),
        dict(kind='RESERVE_EXECUTION', procedure=version, execution=execution),
        dict(kind='RECORD_OUTCOME', procedure=version, execution_id=execution['id'],
             outcome='SUCCESS', evidence=proof['id']),
        dict(kind='ACTIVATE', procedure=version),
    ]
    events = [{'metadata': {'id': f'fixture-decision-{index}', 'actor': 'fixture-operator',
                            'policy_decision': 'fixture-approval', 'at': 10 + index}, 'command': command}
              for index, command in enumerate(commands)]
    path = root / 'promotion.json'
    path.write_bytes(before.encoded({'schema_version': 1, 'events': events}))
    return {'journal': str(path), 'version': version, 'reference_session': finished['session']}


def verify(root, path, scope, client, request, operator, intent, finished, experience):
    config = json.loads(path.read_bytes())
    entry = config['mappings'][0]
    registration = approved_procedure(root, scope, entry, finished, experience)
    entry['sessions']['procedure'] = registration
    path.write_bytes(before.encoded(config))

    # A fixture operator restores the original condition in a new generation.
    # This is separate from the two session-dispatched writes.
    old = native.git_world(root, 'rev-parse', '--verify', native.GIT_REF)
    world = json.loads(native.git_world(root, 'cat-file', 'blob', old.decode()))
    world['fields'].update(second=False, two_version='object-v11', epoch='world-epoch-44')
    world['epoch'] = 'world-epoch-44'
    reference = native.git_world(root, 'hash-object', '-w', '--stdin', data=before.encoded(world))
    native.git_world(root, 'update-ref', native.GIT_REF, reference.decode(), old.decode())
    (root / 'provider-initial-revision').write_bytes(reference)

    def call(operation, **inputs):
        return before.legacy.call(client, request(operation, inputs))['result']

    document = {'kind': 'document', 'contract': 'cg.intent', 'contract_version': '1.0', 'document': intent}
    result = call('start', command_id='reuse-start', intent=document)
    session = result['session']
    assert session['state'] == 'runnable', session
    result = call('continue', session_id=session['session'], expected_revision=session['revision'],
                  command_id='reuse-capture-issue')
    session = result['session']
    assert session['state'] == 'pending_clarification', session
    question = result['interaction']['payload']['questions'][0]
    session = call('clarify', session_id=session['session'], expected_revision=session['revision'],
                   command_id='reuse-clarify', pending_id=session['pending']['id'], answer={
                       'contract': 'cg.clarification-answer', 'contract_version': '2.0',
                       'question_id': question['id'],
                       'value': {'kind': 'TARGET', 'value': entry['sessions']['semantic_clarification']['target']},
                   })['session']
    for stage in ('model', 'prepare'):
        session = call('continue', session_id=session['session'], expected_revision=session['revision'],
                       command_id='reuse-' + stage)['session']
    assert session['state'] == 'pending_consent', session
    receipt = operator(session['session'], 'approve')['reference']
    session = call('approve', session_id=session['session'], expected_revision=session['revision'],
                   pending_id=session['pending']['id'], command_id='reuse-consent', consent={
                       'contract': 'cg.consent-record', 'contract_version': '2.0', 'reference': receipt,
                   })['session']
    session = call('continue', session_id=session['session'], expected_revision=session['revision'],
                   command_id='reuse-dispatch')['session']
    assert session['state'] == 'completed' and session['run'] != finished['run'], session
    proof = retained(before.journal(scope), session['final_evidence'])
    assert proof['approved_procedure'] == registration['version'], proof
    updated = native.git_world(root, 'rev-parse', '--verify', native.GIT_REF)
    assert updated != reference
    assert json.loads(native.git_world(root, 'cat-file', 'blob', updated.decode()))['fields']['second']

    approval_file = root / 'promotion.json'
    promotion = json.loads(approval_file.read_bytes())
    promotion['events'].append({
        'metadata': {'id': 'withdrawal', 'actor': 'fixture-operator',
                     'policy_decision': 'fixture-withdrawal', 'at': 30},
        'command': {'kind': 'DISABLE', 'procedure': registration['version'], 'reason': 'fixture-withdrawal'},
    })
    approval_file.write_bytes(before.encoded(promotion))
    transcript = (root / 'wire.jsonl').read_bytes()
    denied = before.legacy.call(client, request('start', {'command_id': 'revoked-start', 'intent': document}), 'error')
    assert denied['diagnostics'] == [{'code': 'CG_POLICY_DENIED'}], denied
    assert (root / 'wire.jsonl').read_bytes() == transcript
    if destination := os.environ.get('CG_SESSION_EVIDENCE_DIR'):
        (Path(destination) / 'issue-procedure-reuse.json').write_bytes(before.encoded({
            'evidence_kind': 'SYNTHETIC', 'level': 'EXECUTABLE',
            'provider': 'isolated-bare-git', 'issue_read': 'controlled-fixture',
            'reference_run': finished['run'], 'followup_run': session['run'],
            'experience': experience['experience'], 'procedure': registration['version'],
            'before_provider_revision': reference.decode(), 'after_provider_revision': updated.decode(),
            'effect_receipt': proof, 'revoked_start': denied['diagnostics'],
        }))
