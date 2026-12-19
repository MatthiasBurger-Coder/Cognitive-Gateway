"""Operator-owned native write registration and independent controlled MCP peer."""
import copy
import json
import subprocess

import complete_before_session as before

CAPABILITY = 'records.update'
GIT_EFFECT = 'authorized-effect-after-git'
GIT_SEMANTIC_REVOCATION = 'authorized-effect-after-git-semantic-revocation'
GIT_PROCEDURE_REUSE = 'authorized-effect-after-git-procedure-reuse'
GIT_ISSUE_REVOCATION = 'authorized-effect-after-git-issue-revocation'
GIT_ISSUE_SATISFIED = 'authorized-effect-after-git-issue-satisfied'
GIT_ISSUE_CONTINUE = 'authorized-effect-after-git-issue-continue'
GIT_ISSUE_CASES = (GIT_PROCEDURE_REUSE, GIT_ISSUE_REVOCATION, GIT_ISSUE_SATISFIED, GIT_ISSUE_CONTINUE)
GIT_CASES = (GIT_EFFECT, GIT_SEMANTIC_REVOCATION, *GIT_ISSUE_CASES)
GIT_REF = 'refs/cg/qualified-world'
WIRE_TOOL = {
    'name': 'records.update',
    'inputSchema': {'type': 'object', 'properties': {'query': {'type': 'string'}},
                    'required': ['query'], 'additionalProperties': False},
    'outputSchema': {'type': 'object', 'properties': {'object': {'type': 'string'},
                                                    'change_id': {'type': 'string'}},
                     'required': ['object', 'change_id'], 'additionalProperties': False},
}


def native(root, command, **options):
    arguments = [str(before.BIN / 'cg'), command]
    for key, value in options.items():
        path = root / ('effect-' + command + '-' + key + '.json')
        if key == 'catalog':
            path = value
        else:
            path.write_bytes(before.encoded(value))
        arguments.extend(('--' + key, str(path)))
    result = subprocess.run(arguments + ['--json'], capture_output=True, text=True, timeout=40)
    if result.returncode != 0:
        (root / 'effect-native-rejection.json').write_text(result.stdout)
        parsed = json.loads(result.stdout)
        findings = parsed.get('resolution', {}).get('findings', [])
        raise AssertionError((command, parsed.get('error'), [
            (f.get('code'), f.get('attributes')) for f in findings if 'REJECTED' in f.get('code', '')
        ], result.stderr))
    return json.loads(result.stdout)


def git_world(root, *arguments, data=None):
    result = subprocess.run(['/usr/bin/git', '--git-dir', str(root / 'effect-provider.git'), *arguments],
                            input=data, capture_output=True, check=True, timeout=10)
    return result.stdout.strip()


def bind_git_world(root, peer):
    repository = root / 'effect-provider.git'
    subprocess.run(['/usr/bin/git', 'init', '--bare', str(repository)],
                   capture_output=True, check=True, timeout=10)
    initial = git_world(root, 'hash-object', '-w', '--stdin', data=(root / 'atomic-world.json').read_bytes())
    git_world(root, 'update-ref', GIT_REF, initial.decode(), '0' * len(initial))
    (root / 'provider-initial-revision').write_bytes(initial)
    peer = peer.replace('import json,sys,pathlib,os,time', 'import json,sys,pathlib,os,time,subprocess')
    peer = peer.replace('for line in sys.stdin:', '''def git(*arguments,data=None):
 return subprocess.run(['/usr/bin/git','--git-dir',str(root/'effect-provider.git'),*arguments],
                       input=data,capture_output=True,check=True,timeout=10).stdout.strip()
for line in sys.stdin:''')
    peer = peer.replace("world=json.loads((root/'atomic-world.json').read_text())", f"""revision=git('rev-parse','--verify',{GIT_REF!r}).decode()
  world=json.loads(git('cat-file','blob',revision))
  world['change_id']=revision""")
    peer = peer.replace("  world['fields']['two_version']='object-v10'\n  world['epoch']=world['fields']['epoch']='world-epoch-43'", """  epoch=int(world['epoch'].rsplit('-',1)[1])+1
  world['fields']['two_version']=f'object-v{epoch-33}'
  world['epoch']=world['fields']['epoch']=f'world-epoch-{epoch}'""")
    peer = peer.replace("  pending=root/'effect.pending';pending.write_text(json.dumps(world));pending.replace(root/'atomic-world.json')", f"""  expected=(root/'provider-initial-revision').read_text()
  assert revision==expected,'provider refused duplicate or stale mutation'
  world.pop('change_id')
  change=git('hash-object','-w','--stdin',data=json.dumps(world,sort_keys=True).encode()).decode()
  git('update-ref',{GIT_REF!r},change,expected)""")
    return peer.replace("'change_id':'fixture-change-43'", "'change_id':change")


def register(root, entry, runtime, documents, case):
    # Add an exact mutation requirement to the operator's pinned plan. Current
    # native resolution and Context compilation must accept the resulting plan.
    resources = {item['reference']['id']: item for item in entry['resources']}
    from pathlib import Path
    catalog = Path(entry['canonical']['catalog'])
    skill_path = catalog / 'skills' / 'inspect.json'
    skill = json.loads(skill_path.read_bytes())
    read_capability = skill['provided_capabilities'][0]['id']
    skill['provided_capabilities'][0]['constraints'] = []
    skill_path.write_bytes(before.encoded(skill))
    mutation = copy.deepcopy(skill['provided_capabilities'][0])
    mutation.update(id=CAPABILITY, **{'class': 'MUTATE'})
    writer = copy.deepcopy(skill)
    writer.update(id='write', name='controlled writer', provided_capabilities=[mutation],
                  required_capability_ids=[read_capability])
    (catalog / 'skills' / 'write.json').write_bytes(before.encoded(writer))
    agent_path = catalog / 'agents' / 'inspector.json'
    agent = json.loads(agent_path.read_bytes())
    agent['skill_ids'].append('write')
    agent_path.write_bytes(before.encoded(agent))
    process_path = catalog / 'processes' / 'inspect.feature'
    process_path.write_text(process_path.read_text().replace(
        f'Given activity inspect requires capability {read_capability}',
        f'Given activity inspect requires capability {read_capability}\n'
        'Given activity inspect requires capability records.update'))
    process_digest = ('e76109b1c7c044568f738d8030247c9c2e54c7a0f5199914bd4130553dc9068c'
                      if read_capability == 'github.issue.read'
                      else '00dca8fdcf88f21d9a52911ae0ce95ad3bca4968de56aa7f9df719e1c5f52764')

    rules = resources['rules']['document']
    rules['planning']['domain_change'] = CAPABILITY
    rules['resolution']['required_process']['digest'] = process_digest
    process = resources['process']['document']
    process['instance']['definition_digest'] = process_digest
    context = json.loads((before.legacy.FIXTURE / 'context.json').read_text())
    context['scope'] = entry['canonical_scope']
    context['unknown_subjects'] = ['state.first', 'state.second']
    two_steps = case in ('authorized-effect-after-two', 'authorized-effect-after-two-budget')
    for subject, value in [('state.first', not two_steps), ('state.second', False)]:
        suffix = subject.split('.')[1]
        source, observation, fact, evidence = [prefix + '-' + suffix for prefix in ('source', 'observation', 'fact', 'evidence')]
        typed = {'kind': 'BOOLEAN', 'value': value}
        records = context['records']
        records['provenances'].append({
            'id': source, 'source_kind': 'TOOL', 'source_id': 'controlled-native-world',
            'source_reference': 'fixture://world', 'parent_provenance': [],
        })
        records['observations'].append({'id': observation, 'provenance': source, 'subject': subject, 'value': typed})
        records['facts'].append({'id': fact, 'observations': [observation], 'polarity': 'AFFIRMED',
                                 'subject': subject, 'value': typed})
        records['evidence'].append({'id': evidence, 'provenance': source, 'kind': 'REPORT',
                                    'content': {'kind': 'INLINE', 'value': 'Controlled starting world'},
                                    'summary': 'Controlled starting world',
                                    'links': [{'fact': fact, 'relation': 'SUPPORTS'}]})
    assessment = native(root, 'assess', context=context)
    plan = native(root, 'plan', context=assessment, intent=entry['sessions']['intent'], rules=rules, catalog=catalog)
    changes = [item for item in plan['plan']['steps'] if item['kind'] == 'CHANGE']
    assert len(changes) == (2 if two_steps else 1), changes
    step = changes[0]
    resources['plan']['document'] = plan
    resolution = native(root, 'resolve', plan=plan, catalog=catalog, rules=rules, process=process)['resolution']
    policy = entry['canonical']['policy']
    original_facts = copy.deepcopy(next(iter(policy['steps'].values())))
    policy['basis'] = resolution['basis']
    policy['policies'][0]['allowed_capabilities'].append(CAPABILITY)
    policy['steps'] = {item['id']: copy.deepcopy(original_facts) for item in plan['plan']['steps']}
    for change in changes:
        policy['steps'][change['id']]['authorizations'][CAPABILITY] = 'GRANTED'
        policy['steps'][change['id']]['consents'] = {CAPABILITY: 'GRANTED'}
    projection = resources['projection']['document']
    projection['basis'] = resolution['basis']
    projection['step'] = step['id']
    projection['process']['digest'] = process_digest
    projection['workflows'][0]['skill_ids'] = ['inspect', 'write']
    native(root, 'compile', plan=plan, catalog=catalog, rules=rules, process=process, policy=policy, projection=projection)
    for name in ('plan', 'rules', 'process', 'projection'):
        resource = resources[name]
        resource['reference']['digest'] = 'sha256:' + before.digest(resource['document'])
        resource['provenance'][0]['reference'] = resource['reference']
        if name != 'projection':
            entry['canonical'][name] = resource['reference']
    runtime['plan'] = {key: resources['plan']['reference'][key] for key in ('id', 'revision', 'digest')}
    runtime['step'] = step['id']
    entry['sessions']['connector_goal']['plan'] = runtime['plan']
    entry['sessions']['connector_goal']['steps'] = [change['id'] for change in changes]
    documents['association']['body']['step'] = step['id']
    documents['policy']['body'] = policy
    documents['read-projection']['body'] = projection
    write_tool = copy.deepcopy(WIRE_TOOL)
    if case == 'authorized-effect-bad-ack-schema':
        schema = write_tool['outputSchema']
        del schema['properties']['change_id']
        schema['required'].remove('change_id')
    documents['mapping']['body']['records'].append({
        'capability': CAPABILITY, 'class': 'MUTATE', 'consent': 'required',
        'idempotency': 'non_idempotent', 'idempotency_key': None, 'kind': 'tool',
        'name': write_tool['name'], 'reference': 'mapping.update', 'result_schema': write_tool['outputSchema'],
        'retry_safety': 'never', 'side_effects': 'mutation', 'source': 'observed.change',
    })
    documents['manifest']['body']['inventory'].append({
        'kind': 'tool', 'name': write_tool['name'], 'capability_mapping_ref': 'mapping.update',
        'source_mapping_ref': 'mapping.update',
        'schema_digest': before.digest({'discovery_schema_version': '1.0', 'kind': 'tool', 'entry': write_tool}),
    })
    if case == 'authorized-effect-unregistered-read-mapping':
        documents['mapping']['body']['records'][0]['reference'] = 'mapping.unregistered-read'
        documents['manifest']['body']['inventory'][0].update(
            capability_mapping_ref='mapping.unregistered-read', source_mapping_ref='mapping.unregistered-read')
    quotes = documents['quotes']['body']
    quote = before.legacy.amount(2 if case == 'authorized-effect-bad-quote' else 1)
    quotes['operations'].append({'mapping_reference': 'mapping.update', 'amounts': quote})
    session = entry['sessions']
    session['resource_limits']['amounts'] = before.legacy.sum_amounts(
        session['resource_limits']['amounts'], before.legacy.amount(2))
    # Discovery and the mutation have separate retrieval projections.
    session['resource_limits']['amounts'] = before.legacy.sum_amounts(
        session['resource_limits']['amounts'], {**before.legacy.amount(), 'connector_calls': 0})
    if case == 'authorized-effect-partial-batch':
        session['resource_limits']['amounts'] = before.legacy.sum_amounts(
            session['resource_limits']['amounts'], before.legacy.amount())
    session['max_actions'] = 3
    after_enabled = case.startswith('authorized-effect-after')
    if after_enabled:
        read_path = root / 'wire-tool.json'
        read = json.loads(read_path.read_bytes())
        read['outputSchema']['properties']['change_id'] = {'type': 'string'}
        read['outputSchema']['required'].append('change_id')
        read_path.write_bytes(before.encoded(read))
        documents['mapping']['body']['records'][0]['result_schema'] = read['outputSchema']
        documents['manifest']['body']['inventory'][0]['schema_digest'] = before.digest(
            {'discovery_schema_version': '1.0', 'kind': 'tool', 'entry': read})
        session['resource_limits']['amounts'] = before.legacy.sum_amounts(
            session['resource_limits']['amounts'], before.legacy.sum_amounts(
                before.legacy.amount(), before.legacy.amount()))
        runtime['effect_after'] = True
    runtime['effect_inventory'] = [CAPABILITY]
    runtime['effect_arguments'] = {CAPABILITY: {'query': {'kind': 'STRING', 'value': 'first' if two_steps else 'project'}}}
    # Leave enough per-call time for live journal validation on CI. The
    # coordinator still caps the whole effect claim at its 30-second lease.
    runtime['limits']['call_timeout_ms'] = 20_000
    if two_steps:
        session['resource_limits']['amounts'] = {
            unit: limit * 2 for unit, limit in session['resource_limits']['amounts'].items()
        }
        session['max_actions'] = 6
        initial_world = json.loads((root / 'atomic-world.json').read_bytes())
        initial_world['fields']['first'] = False
        (root / 'atomic-world.json').write_bytes(before.encoded(initial_world))
    credentials = json.loads((root / 'credentials.json').read_bytes())
    credentials['profiles']['records.local']['tools'].append(WIRE_TOOL['name'])
    (root / 'credentials.json').write_bytes(before.encoded(credentials))
    (root / 'wire-effect.json').write_bytes(before.encoded(write_tool))
    peer = (root / 'peer.py').read_text().replace("v={'tools':[tool]}", "v={'tools':[tool,json.loads((root/'wire-effect.json').read_text())]}")
    if case in ('authorized-effect-peer-scope-drift', 'authorized-effect-peer-issuer-drift', GIT_ISSUE_REVOCATION):
        if case == GIT_ISSUE_REVOCATION:
            drift = ("['semantic_clarification']['target']="
                     "admission['mappings'][0]['sessions']['semantic_clarification']"
                     "['capture']['relevant_facts'][1]['value']['value']")
        else:
            drift = "['enabled']=False" if case.endswith('scope-drift') else "['issuers']=[]"
        peer = peer.replace(" m=r['method']", """ m=r['method']
 if m=='tools/list' and (root/'drift-admission').exists():
  admission_path=root/(root/'drift-admission').read_text()
  admission=json.loads(admission_path.read_text())
  admission['mappings'][0]['sessions']""" + drift + """
  replacement=root/'admission.pending';replacement.write_text(json.dumps(admission));replacement.replace(admission_path)
""")
    Update = '''
 elif m=='tools/call' and r['params']['name']=='records.update':
  assert r['params']['arguments']=={'query':'project'}
  world=json.loads((root/'atomic-world.json').read_text())
  world['fields']['second']=True
  world['fields']['two_version']='object-v10'
  world['epoch']=world['fields']['epoch']='world-epoch-43'
  pending=root/'effect.pending';pending.write_text(json.dumps(world));pending.replace(root/'atomic-world.json')
  v={'content':[],'structuredContent':{'object':'target-project','change_id':'fixture-change-43'},'isError':False}
'''
    peer = peer.replace(" elif m=='tools/call':", Update + " elif m=='tools/call':", 1)
    if case == 'authorized-effect-crash-after-send':
        peer = peer.replace("  v={'content':[],'structuredContent':{'object':'target-project','change_id':'fixture-change-43'},'isError':False}",
                            """  (root/'mutation-waiting').touch();until=time.monotonic()+20
  while not (root/'release-mutation').exists():
   assert time.monotonic()<until,'qualification mutation barrier timed out'
   time.sleep(.01)
  v={'content':[],'structuredContent':{'object':'target-project','change_id':'fixture-change-43'},'isError':False}""")
    if case == 'authorized-effect-lost-response':
        peer = peer.replace("  v={'content':[],'structuredContent':{'object':'target-project','change_id':'fixture-change-43'},'isError':False}",
                            "  raise SystemExit(0)")
    if case == 'authorized-effect-partial-batch':
        peer = peer.replace("  world['fields']['second']=True", "  already_changed=world['fields']['second']\n  world['fields']['second']=True")
        peer = peer.replace("  world['epoch']=world['fields']['epoch']='world-epoch-43'",
                            "  world['epoch']=world['fields']['epoch']='world-epoch-44' if already_changed else 'world-epoch-43'")
        peer = peer.replace("  v={'content':[],'structuredContent':{'object':'target-project','change_id':'fixture-change-43'},'isError':False}",
                            "  if already_changed: raise SystemExit(0)\n  v={'content':[],'structuredContent':{'object':'target-project','change_id':'fixture-change-43'},'isError':False}")
    if after_enabled:
        change_id = 'different-change' if case == 'authorized-effect-after-wrong-change' else 'fixture-change-43'
        goal_value = case != 'authorized-effect-after-goal-unmet'
        peer = peer.replace("  world['fields']['second']=True",
                            f"  world['change_id']={change_id!r}\n  world['fields']['second']={goal_value!r}")
        peer = peer.replace("  result=dict(world['fields']);", "  result=dict(world['fields']);result['change_id']=world.get('change_id','before');")
    if two_steps:
        first = peer.index("  assert r['params']['arguments']=={'query':'project'}")
        last = peer.index(" elif m=='tools/call':", first)
        peer = peer[:first] + '''  selector=r['params']['arguments']['query']
  assert selector in ('first','second')
  world=json.loads((root/'atomic-world.json').read_text())
  assert not world['fields'][selector],'duplicate physical effect'
  epoch=int(world['epoch'].rsplit('-',1)[1])+1
  world['fields'][selector]=True
  world['fields'][('one' if selector=='first' else 'two')+'_version']=f'object-v{epoch}'
  world['epoch']=world['fields']['epoch']=f'world-epoch-{epoch}'
  world['change_id']=f'fixture-change-{epoch}'
  pending=root/'effect.pending';pending.write_text(json.dumps(world));pending.replace(root/'atomic-world.json')
  v={'content':[],'structuredContent':{'object':'target-project','change_id':world['change_id']},'isError':False}
''' + peer[last:]
    if case in GIT_CASES:
        peer = bind_git_world(root, peer)
    (root / 'peer.py').write_text(peer)


def second_step(root, entry, runtime, documents):
    step = entry['sessions']['connector_goal']['steps'][1]
    directory = root / 'second-step'
    directory.mkdir()
    docs = copy.deepcopy(documents)
    for name, row in docs.items():
        row['path'] = directory / (name + '.json')
    docs['read-projection']['body']['step'] = step
    docs['association']['body']['step'] = step
    following = copy.deepcopy(runtime)
    following.update(id='second-effect-runtime', step=step,
                     effect_arguments={CAPABILITY: {'query': {'kind': 'STRING', 'value': 'second'}}})
    following = before.repin_registry(following, docs)
    for row in docs.values():
        row['path'].write_bytes(before.encoded(row['body']))
    entry['sessions']['connector_step_runtimes'] = {step: following}
