"""Independent validation of the observable readonly preparation state."""
import copy
import json
from pathlib import Path
import unittest

from jsonschema import Draft202012Validator

ROOT = Path(__file__).resolve().parents[2]


class SessionReadonlyDispatchContract(unittest.TestCase):
    def test_reserved_dispatch_is_inspectable_through_both_public_snapshot_schemas(self):
        common = json.loads((ROOT / 'schemas/codex/v2/common.schema.json').read_text())
        response = json.loads((ROOT / 'schemas/codex/v2/response.schema.json').read_text())
        Draft202012Validator.check_schema(common)
        Draft202012Validator.check_schema(response)
        snapshot = dict(session='task', run='run', revision=2, state='dispatching',
                        pending=None, dispatch='observe-run-2',
                        dispatch_knowledge='reserved', command_outcome=None,
                        final_evidence=None)
        snapshot_schema = common['$defs']['snapshot']
        envelope = dict(schema_version='2.0',
                        scope=dict(workspace_id='workspace', project_id='project', binding_id='binding'),
                        operation='session.inspect', correlation=dict(request_id='inspect'), status='ok',
                        result=dict(session=snapshot, interaction=None,
                                    budget=dict(actions=1, retries=0, max_actions=2,
                                                max_retries=0, deadline_ms=300000)), diagnostics=[])
        Draft202012Validator(snapshot_schema).validate(snapshot)
        Draft202012Validator(response).validate(envelope)
        for state in ['preparing', 'preparation', 'provider_running', '', None]:
            bad = copy.deepcopy(envelope)
            bad['result']['session']['state'] = state
            self.assertFalse(Draft202012Validator(snapshot_schema).is_valid(bad['result']['session']))
            self.assertFalse(Draft202012Validator(response).is_valid(bad))

    def test_semantic_question_and_reply_are_distinct_from_source_and_consent(self):
        def validator(schema):
            path = ROOT / f'schemas/codex/v2/{schema}.schema.json'
            return Draft202012Validator(json.loads(path.read_text()))

        pending = dict(id='semantic-run-2', issued_revision=2, expires_at_ms=200000)
        question = dict(id='q-' + 'b' * 64, field='input.region', expected='Literal',
                        reason='MISSING_REQUIRED_FIELD', diagnostic='SEM_MISSING_REQUIRED_FIELD')
        interaction = dict(kind='semantic', payload=dict(pending=pending,
                           semantic_revision='a' * 64, questions=[question]))
        scope = dict(workspace_id='workspace', project_id='project', binding_id='binding')
        correlation = dict(request_id='semantic-reply')
        response = dict(schema_version='2.0', scope=scope, operation='session.inspect',
                        correlation=correlation, status='ok', diagnostics=[],
                        result=dict(session=dict(session='task', run='run', revision=2,
                                   state='pending_clarification', pending=pending, dispatch=None,
                                   dispatch_knowledge='none', command_outcome=None, final_evidence=None),
                                    interaction=interaction, budget=dict(actions=1, retries=0,
                                        max_actions=2, max_retries=0, deadline_ms=300000)))
        validator('response').validate(response)
        answer = dict(contract='cg.clarification-answer', contract_version='2.0',
                      question_id=question['id'], value=dict(kind='LITERAL',
                                                            value=dict(kind='BOOLEAN', value=True)))
        request = dict(schema_version='2.0', scope=scope, operation='session.clarify',
                       correlation=correlation, execution=dict(operating_mode='DEVELOPMENT',
                                                                execution_profile='FULL_PATH'),
                       input=dict(session_id='task', command_id='semantic-reply', expected_revision=2,
                                  pending_id=pending['id'], answer=answer))
        validator('request').validate(request)
        for extra in ('consent', 'selected_source', 'approved'):
            altered = copy.deepcopy(request)
            altered['input']['answer'][extra] = True
            self.assertFalse(validator('request').is_valid(altered))
        for hidden in ('capture_digest', 'binding', 'replies'):
            altered = copy.deepcopy(response)
            altered['result']['interaction']['payload'][hidden] = 'internal'
            self.assertFalse(validator('response').is_valid(altered))
